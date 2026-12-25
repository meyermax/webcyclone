//! The commands of the tasks (R33, docs/decisions/0206).
//!
//! - `git.open-task` lists the issues of the person; a row runs `git.task-prepare`, which shows the tab of the issue, and
//!   `git.search-tasks` asks for words and lists what the server found by them.
//! - In the tab `git.task-choose-from` and `git.task-choose-step` show lists, a row of them runs `git.task-set`;
//!   `git.open-task-now` opens the task.
//! - `git.switch-task` lists the tasks of the project; a row checks out the branch of one.
//! - Of the task of the current branch: `git.change-task-state` lists the steps of its issue, a row runs
//!   `git.task-take-step`; `git.browse-task` opens its page, `git.close-task` makes it no task any more.

use webcyclone_plugin_api::{
    commands::{Argument, Command, Parameter},
    diagnostics::Severity,
    dialogs::TextPrompt,
    errors::ApiError,
    manifest::Contribution,
    native_views::EditorView,
    notifications::Notification,
    pick_lists::{PickAnchor, PickItem, PickList},
    search::CommandTarget,
    settings::Setting,
    texts::{Label as Shown, Message},
    values::{Value, ValueKind},
};

use super::{shown, why};
use crate::{
    Git,
    actions::CHECKOUT,
    branches::{LOCAL, REMOTE},
    diff::commands::no_views,
    jira::{Card, commands::LOG_IN},
    operations::Told,
    review::server::Trouble,
};

/// The tab of an issue: the `editor-view` and its factory, whose key is the number of the issue.
pub const PAGE: &str = "git.task";
pub const OPEN: &str = "git.open-task";
pub const PREPARE: &str = "git.task-prepare";
pub const OPEN_NOW: &str = "git.open-task-now";
pub const SEARCH: &str = "git.search-tasks";
const SEARCH_WORDS: &str = "git.search-tasks-by";
const SEARCH_PROMPT: &str = "git.search-tasks-words";
/// Lists of the tab; a row sets its part of the tab.
pub const CHOOSE_FROM: &str = "git.task-choose-from";
pub const CHOOSE_STEP: &str = "git.task-choose-step";
pub const SET: &str = "git.task-set";
pub const SWITCH: &str = "git.switch-task";
pub const CHANGE_STATE: &str = "git.change-task-state";
pub const TAKE_STEP: &str = "git.task-take-step";
pub const BROWSE: &str = "git.browse-task";
pub const CLOSE: &str = "git.close-task";

pub const ISSUE: &str = "issue";
pub const WHAT: &str = "what";
pub const VALUE: &str = "value";
pub const TITLE: &str = "title";
const TEXT: &str = "text";

/// What [`SET`] sets.
pub const FROM: &str = "from";
pub const STEP: &str = "step";

/// Which issues the list has, in the language of Jira.
pub const QUERY_SETTING: &str = "git.task-query";
/// The name of the branch and the message of a commit, with `{key}` and `{title}`.
pub const BRANCH_SETTING: &str = "git.task-branch";
pub const MESSAGE_SETTING: &str = "git.task-message";
const QUERY: &str = "assignee = currentUser() AND resolution = Unresolved ORDER BY updated DESC";

/// The state of an issue is another one now, or is not and why.
const MOVED: &str = "git.task-moved";
const NOT_MOVED: &str = "git.task-not-moved";
const NO_TASK: &str = "git.no-task";

const ON_THE_TAB: &str = "view == git.task";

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
    let list = |id: &str, title: &str| {
        Contribution::from(PickList {
            id: id.into(),
            title_key: title.into(),
            placeholder_key: None,
        })
    };
    let setting = |key: &str, default: &str, description: &str| {
        Contribution::from(Setting {
            key: key.into(),
            kind: ValueKind::Text,
            default: Value::Text(default.into()),
            description_key: description.into(),
            choices: Vec::new(),
            program: false,
        })
    };
    let notification = |id: &str, severity, text: &str| {
        Contribution::from(Notification {
            id: id.into(),
            severity,
            text_key: text.into(),
            actions: Vec::new(),
        })
    };
    let on_the_tab = Some(ON_THE_TAB);
    vec![
        EditorView { id: PAGE.into() }.into(),
        command(OPEN, "commands.open-task", None, &[]),
        list(OPEN, "tasks.open"),
        command(PREPARE, "commands.task-prepare", None, &[ISSUE]),
        command(OPEN_NOW, "commands.open-task-now", on_the_tab, &[]),
        command(SEARCH, "commands.search-tasks", None, &[]),
        command(SEARCH_WORDS, "commands.search-tasks-by", None, &[TEXT]),
        TextPrompt {
            id: SEARCH_PROMPT.into(),
            title_key: "tasks.search".into(),
            placeholder_key: Some("tasks.search-placeholder".into()),
            command: SEARCH_WORDS.into(),
        }
        .into(),
        command(CHOOSE_FROM, "commands.task-choose-from", on_the_tab, &[]),
        list(CHOOSE_FROM, "tasks.from"),
        command(CHOOSE_STEP, "commands.task-choose-step", on_the_tab, &[]),
        list(CHOOSE_STEP, "tasks.step"),
        command(SET, "commands.task-set", None, &[WHAT, VALUE, TITLE]),
        command(SWITCH, "commands.switch-task", None, &[]),
        list(SWITCH, "tasks.switch"),
        command(CHANGE_STATE, "commands.change-task-state", None, &[]),
        list(CHANGE_STATE, "tasks.step"),
        command(
            TAKE_STEP,
            "commands.task-take-step",
            None,
            &[ISSUE, STEP, TITLE],
        ),
        command(BROWSE, "commands.browse-task", None, &[]),
        command(CLOSE, "commands.close-task", None, &[]),
        setting(QUERY_SETTING, QUERY, "settings.task-query"),
        setting(BRANCH_SETTING, "{key}", "settings.task-branch"),
        setting(MESSAGE_SETTING, "{key} {title}", "settings.task-message"),
        notification(MOVED, Severity::Information, "tasks.moved"),
        notification(NOT_MOVED, Severity::Warning, "tasks.not-moved"),
        notification(NO_TASK, Severity::Warning, "tasks.no-task"),
    ]
}

fn text(arguments: &[Argument], name: &str) -> Option<String> {
    let argument = arguments.iter().find(|argument| argument.name == name)?;
    match &argument.value {
        Value::Text(text) => Some(text.clone()),
        _ => None,
    }
}

fn row(
    label: Shown,
    detail: Option<String>,
    command: &str,
    arguments: &[(&str, &str)],
) -> PickItem {
    let arguments = arguments.iter();
    let arguments = arguments.map(|(name, value)| Argument::new(*name, (*value).to_owned()));
    PickItem {
        label,
        detail,
        icon: None,
        group_key: None,
        pinned: false,
        command: CommandTarget {
            command: command.into(),
            arguments: arguments.collect(),
        },
    }
}

fn words(key: &str) -> Shown {
    Shown::Message(Message::new(key))
}

fn issues(cards: &[Card]) -> Vec<PickItem> {
    let rows = cards.iter().map(|card| {
        let label = Shown::Data(format!("{} {}", card.key, card.title));
        let detail = (!card.status.is_empty()).then(|| card.status.clone());
        row(label, detail, PREPARE, &[(ISSUE, &card.key)])
    });
    rows.collect()
}

impl Git {
    pub(super) fn show_the_list(
        &self,
        list: &str,
        context: Option<String>,
    ) -> Result<(), ApiError> {
        let lists = &self.host.pick_lists;
        lists.show(list.into(), context, PickAnchor::Center)
    }

    /// Runs a command of the tasks; `None` when it is not one.
    pub(crate) async fn task_command(
        &self,
        command: &str,
        arguments: &[Argument],
    ) -> Option<Result<(), ApiError>> {
        // What asks the server needs the account of the person.
        let needs_an_account = [OPEN, SEARCH, SEARCH_WORDS, PREPARE, CHANGE_STATE];
        if needs_an_account.contains(&command) && self.jira().account().is_none() {
            return self.jira_command(LOG_IN).await;
        }
        let dialogs = &self.host.dialogs;
        Some(match command {
            OPEN => self.show_the_list(OPEN, None),
            SEARCH => dialogs.ask_text(SEARCH_PROMPT.into(), String::new(), None, Vec::new()),
            SEARCH_WORDS => {
                let words = text(arguments, TEXT).unwrap_or_default();
                let words = words.trim().to_owned();
                self.show_the_list(OPEN, (!words.is_empty()).then_some(words))
            }
            PREPARE => match text(arguments, ISSUE).filter(|issue| !issue.is_empty()) {
                Some(issue) => self.host.native_views.open(PAGE.into(), issue, true),
                None => Ok(()),
            },
            OPEN_NOW | CHOOSE_FROM | CHOOSE_STEP | SET => match &self.main_thread {
                Some(window) => window.run(command.to_owned(), arguments.to_vec()).await,
                None => Err(no_views(command)),
            },
            SWITCH => self.show_the_list(SWITCH, None),
            CHANGE_STATE => match self.task_now() {
                Some(task) => self.show_the_list(CHANGE_STATE, Some(task.key)),
                None => self.say(NO_TASK),
            },
            TAKE_STEP => {
                let of = |name: &str| text(arguments, name).unwrap_or_default();
                self.take_the_step(&of(ISSUE), &of(STEP), &of(TITLE)).await;
                Ok(())
            }
            BROWSE => match self.task_now() {
                Some(task) => self.host.system.open_url(task.address).await,
                None => self.say(NO_TASK),
            },
            CLOSE => match self.task_now() {
                Some(_) => self.forget_the_task(),
                None => self.say(NO_TASK),
            },
            _ => return None,
        })
    }

    async fn take_the_step(&self, issue: &str, step: &str, title: &str) {
        let told = match self.jira().take(issue, step).await {
            Ok(()) => Told::new(MOVED).with("status", title),
            Err(trouble) => {
                let reason = match trouble {
                    Trouble::NoConnection(words)
                    | Trouble::NoProgram(words)
                    | Trouble::Forbidden(words) => words,
                    Trouble::Refused { status, words } => format!("{status} {words}"),
                    // The list says these in the words of the program.
                    _ => {
                        let _ = self.show_the_list(CHANGE_STATE, Some(issue.to_owned()));
                        return;
                    }
                };
                Told::new(NOT_MOVED).with("reason", reason.trim())
            }
        };
        self.tell(told.with("key", issue));
    }

    /// The rows of a list of the tasks; `None`: it is not one of them.
    pub(crate) async fn task_items(
        &self,
        list: &str,
        context: Option<String>,
    ) -> Option<Result<Vec<PickItem>, ApiError>> {
        let rows = match list {
            OPEN => self.issue_items(context).await,
            SWITCH => self.items_of_the_tasks().await,
            CHOOSE_FROM => self.branches_to_begin_from().await,
            CHOOSE_STEP => {
                let mut rows = vec![row(
                    words("tasks.no-step"),
                    None,
                    SET,
                    &[(WHAT, STEP), (VALUE, ""), (TITLE, "")],
                )];
                let steps = self.step_items(&context?, SET, CHOOSE_STEP).await;
                rows.extend(steps);
                rows
            }
            CHANGE_STATE => self.step_items(&context?, TAKE_STEP, CHANGE_STATE).await,
            _ => return None,
        };
        Some(Ok(rows))
    }

    async fn issue_items(&self, searched: Option<String>) -> Vec<PickItem> {
        let found = match &searched {
            Some(words) => self.jira().search(words).await,
            None => self.jira().issues(&self.text_of(QUERY_SETTING)).await,
        };
        let mut rows = match &found {
            Ok(cards) if cards.is_empty() => vec![row(words("tasks.none"), None, SEARCH, &[])],
            Ok(cards) => issues(cards),
            // Why the server did not say it, in the place of the rows; a press asks again.
            Err(trouble) => vec![row(Shown::Message(why(trouble)), None, OPEN, &[])],
        };
        let mut search = row(words("tasks.search-row"), None, SEARCH, &[]);
        search.pinned = true;
        rows.push(search);
        rows
    }

    /// The tasks whose branches are there, the one of the current branch marked.
    async fn items_of_the_tasks(&self) -> Vec<PickItem> {
        let branches = match self.repository_now().await {
            true => self.read_branches().await.ok().unwrap_or_default(),
            false => Default::default(),
        };
        let now = self.task_now();
        let tasks = self.tasks().into_iter();
        let tasks = tasks.filter(|task| branches.local(&task.branch).is_some());
        let mut rows: Vec<PickItem> = tasks
            .map(|task| {
                let detail = match now.as_ref() == Some(&task) {
                    true => format!("✓ {}", task.branch),
                    false => task.branch.clone(),
                };
                let label = Shown::Data(format!("{} {}", task.key, task.title));
                let branch = format!("{LOCAL}{}", task.branch);
                row(label, Some(detail), CHECKOUT, &[("branch", &branch)])
            })
            .collect();
        rows.push(row(words("commands.open-task"), None, OPEN, &[]));
        if now.is_some() {
            rows.push(row(
                words("commands.change-task-state"),
                None,
                CHANGE_STATE,
                &[],
            ));
            rows.push(row(words("commands.browse-task"), None, BROWSE, &[]));
            rows.push(row(words("commands.close-task"), None, CLOSE, &[]));
        }
        rows
    }

    async fn branches_to_begin_from(&self) -> Vec<PickItem> {
        let Ok(branches) = self.read_branches().await else {
            return Vec::new();
        };
        let of = |full: String, shown: &str| {
            let arguments = [(WHAT, FROM), (VALUE, full.as_str()), (TITLE, shown)];
            row(Shown::Data(shown.to_owned()), None, SET, &arguments)
        };
        let local = branches.local.iter();
        let local = local.map(|branch| of(format!("{LOCAL}{}", branch.name), &branch.name));
        // `origin/HEAD` is another name of the main one.
        let remote = branches
            .remote
            .iter()
            .filter(|branch| branch.branch != "HEAD");
        let remote = remote.map(|branch| of(format!("{REMOTE}{}", branch.name), &branch.name));
        local.chain(remote).collect()
    }

    async fn step_items(&self, issue: &str, command: &str, again: &str) -> Vec<PickItem> {
        match self.jira().steps(issue).await {
            Ok(steps) => {
                let rows = steps.iter().map(|step| {
                    let (label, leads) = shown(step);
                    let title = leads.clone().unwrap_or_else(|| label.clone());
                    // The tab takes a part of itself, the current task its issue and the step.
                    let arguments = match command {
                        SET => [(WHAT, STEP), (VALUE, &*step.id), (TITLE, &*title)],
                        _ => [(ISSUE, issue), (STEP, &*step.id), (TITLE, &*title)],
                    };
                    row(Shown::Data(label), leads, command, &arguments)
                });
                rows.collect()
            }
            Err(trouble) => vec![row(Shown::Message(why(&trouble)), None, again, &[])],
        }
    }
}
