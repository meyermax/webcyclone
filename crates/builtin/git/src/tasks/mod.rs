//! The tasks of the person (R33, RN-115, RN-116, GT-203, docs/decisions/0206): an issue of Jira is opened as a task, which has
//! a branch. While that branch is the current one, its words begin the message of a commit; another task is another
//! branch. The account and the server are the ones of the cards (`crate::jira`).
//!
//! What is opened is kept in the project. The state of an issue is changed by the person only: other people see it.

use std::sync::Arc;

use serde_json::{Value, json};
use webcyclone_plugin_api::{
    BoxFuture, errors::ApiError, storage::Store, texts::Message, values::Value as Setting,
};

use crate::{
    Git,
    branches::{self, LOCAL, NameProblem},
    jira::{Card, Step},
    operations::Operation,
    repository::Head,
    review::{said, server::Trouble},
};

pub mod commands;

use commands::{BRANCH_SETTING, MESSAGE_SETTING, PAGE};

/// The key of the tasks in the data of the plugin for the project.
const KEPT: &str = "tasks";
/// So many are remembered, the last opened first.
const REMEMBERED: usize = 50;
/// The words of a title in the name of a branch are at most so long.
const IN_A_NAME: usize = 50;

/// An issue that the person opened as a task.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Task {
    /// `SHOP-12`.
    pub key: String,
    pub title: String,
    /// Its page in the browser.
    pub address: String,
    /// The short name of its local branch.
    pub branch: String,
}

impl Task {
    fn read(value: &Value) -> Option<Self> {
        let text = |name: &str| value[name].as_str().map(str::to_owned);
        Some(Self {
            key: text("key")?,
            title: text("title")?,
            address: text("address")?,
            branch: text("branch")?,
        })
    }

    fn written(&self) -> Value {
        json!({
            "key": self.key, "title": self.title, "address": self.address, "branch": self.branch,
        })
    }
}

/// What the tab of an issue begins with.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Opening {
    pub card: Card,
    /// The branch of the task, when it was opened before, else the one that the setting makes of it.
    pub branch: String,
    /// The local branches: the name of one of them is checked out, another one is made.
    pub branches: Vec<String>,
    /// The current one, which a new branch begins from unless the person chooses another; empty: none.
    pub current: String,
}

/// What the person decided in the tab.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Order {
    pub card: Card,
    pub branch: String,
    /// The full name of the branch that a new one begins from; `None`: the current one.
    pub from: Option<String>,
    /// The id of the step that changes the state of the issue; `None`: it stays.
    pub step: Option<String>,
}

/// A text of a setting with the issue in it: `{key}` and `{title}`.
fn filled(template: &str, key: &str, title: &str) -> String {
    // The title goes last: what stands in it is no place to fill.
    template.replace("{key}", key).replace("{title}", title)
}

/// The name of a branch by the setting.
fn branch_of(template: &str, card: &Card) -> String {
    let name = filled(template, &card.key, &plain(&card.title));
    // A title without a letter leaves its dash.
    let name = name.trim_matches(|sign: char| matches!(sign, '-' | '_' | '/' | '.' | ' '));
    match name.is_empty() {
        true => card.key.clone(),
        false => name.replace(' ', "-"),
    }
}

/// `Pay by card (new)` as `pay-by-card-new`, whole words of it.
fn plain(title: &str) -> String {
    let words = title.split(|sign: char| !sign.is_alphanumeric());
    let words = words.filter(|word| !word.is_empty());
    let mut plain = String::new();
    for word in words {
        let word = word.to_lowercase();
        let length = plain.chars().count() + word.chars().count() + 1;
        if length > IN_A_NAME && !plain.is_empty() {
            break;
        }
        if !plain.is_empty() {
            plain.push('-');
        }
        plain.push_str(&word);
    }
    plain
}

/// Why Jira did not say it or did not do it.
pub(crate) fn why(trouble: &Trouble) -> Message {
    match trouble {
        // The words of the merge requests name a project.
        Trouble::NotFound => Message::new("tasks.not-found"),
        other => said(other),
    }
}

/// The tasks with this one first; it is there once, and a branch has one task.
fn with(task: Task, tasks: Vec<Task>) -> Vec<Task> {
    let others = tasks.into_iter();
    let others = others.filter(|other| other.key != task.key && other.branch != task.branch);
    let tasks = std::iter::once(task.clone()).chain(others);
    tasks.take(REMEMBERED).collect()
}

impl Git {
    fn text_of(&self, setting: &str) -> String {
        match self.host.settings.get(setting.into()) {
            Ok(Setting::Text(text)) => text,
            _ => String::new(),
        }
    }

    /// The tasks of the project, the last opened first.
    pub(crate) fn tasks(&self) -> Vec<Task> {
        let kept = self.host.storage.get(Store::Project, KEPT.into());
        let kept = kept.ok().flatten().unwrap_or_default();
        let kept: Vec<Value> = serde_json::from_str(&kept).unwrap_or_default();
        kept.iter().filter_map(Task::read).collect()
    }

    fn keep_the_tasks(&self, tasks: &[Task]) -> Result<(), ApiError> {
        let tasks: Vec<Value> = tasks.iter().map(Task::written).collect();
        let kept = (!tasks.is_empty()).then(|| Value::from(tasks).to_string());
        let storage = &self.host.storage;
        storage.set(Store::Project, KEPT.into(), kept)
    }

    fn branch_with_the_task(&self) -> Option<String> {
        match self.snapshot()?.head {
            Head::Branch { name, .. } | Head::Unborn { name } => Some(name),
            _ => None,
        }
    }

    /// The task of the current branch.
    pub(crate) fn task_now(&self) -> Option<Task> {
        let branch = self.branch_with_the_task()?;
        let mut tasks = self.tasks().into_iter();
        tasks.find(|task| task.branch == branch)
    }

    /// The message of the next commit begins with the words of the task of the current branch.
    pub(crate) fn begin_the_message(&self) {
        let words = self.task_now().map(|task| {
            let template = self.text_of(MESSAGE_SETTING);
            filled(&template, &task.key, &task.title)
        });
        let words = words.filter(|words| !words.trim().is_empty());
        self.commit.begin_with(words);
    }

    /// The task of the current branch is one no more; its branch and its issue stay as they are.
    fn forget_the_task(&self) -> Result<(), ApiError> {
        if let Some(now) = self.task_now() {
            let mut tasks = self.tasks();
            tasks.retain(|task| *task != now);
            self.keep_the_tasks(&tasks)?;
            self.begin_the_message();
        }
        Ok(())
    }

    async fn opening(&self, key: &str) -> Result<Opening, Trouble> {
        let card = self.jira().issue(key).await?;
        // Without a repository there is no branch to offer, and the tab says so.
        let branches = match self.repository_now().await {
            true => self.read_branches().await.ok(),
            false => None,
        };
        let branches = branches.map(|branches| branches.local).unwrap_or_default();
        let branches: Vec<String> = branches.into_iter().map(|branch| branch.name).collect();
        let mut tasks = self.tasks().into_iter();
        let before = tasks.find(|task| task.key == card.key && branches.contains(&task.branch));
        let branch = match before {
            Some(task) => task.branch,
            None => branch_of(&self.text_of(BRANCH_SETTING), &card),
        };
        Ok(Opening {
            card,
            branch,
            branches,
            current: self.branch_with_the_task().unwrap_or_default(),
        })
    }

    /// Opens the task. What the server or the names refuse is said before anything is done; the checkout goes into the
    /// queue of the operations and says itself how it went.
    async fn open_the_task(&self, order: Order) -> Result<(), Message> {
        let name = order.branch.trim().to_owned();
        if !self.repository_now().await {
            return Err(Message::new("tasks.no-repository"));
        }
        let branches = self.read_branches().await;
        let branches = branches
            .map_err(|failure| Message::new("reviews.failed").with("reason", failure.text))?;
        let is_there = branches.local(&name).is_some();
        if !is_there && let Err(problem) = branches::check_name(&name, &branches) {
            let key = match problem {
                NameProblem::Empty => "branches.errors.empty",
                NameProblem::Invalid => "branches.errors.invalid",
                NameProblem::Taken => "branches.errors.taken",
            };
            return Err(Message::new(key).with("name", name));
        }
        if let Some(step) = &order.step {
            let moved = self.jira().take(&order.card.key, step).await;
            moved.map_err(|trouble| why(&trouble))?;
        }
        let task = Task {
            key: order.card.key.clone(),
            title: order.card.title,
            address: order.card.address,
            branch: name.clone(),
        };
        let refused = |error: ApiError| Message::new("tasks.failed").with("reason", error.message);
        let tasks = with(task, self.tasks());
        self.keep_the_tasks(&tasks).map_err(refused)?;
        let operation = match is_there {
            true if self.branch_with_the_task().as_deref() == Some(&*name) => None,
            true => Some(Operation::Checkout {
                branch: format!("{LOCAL}{name}"),
            }),
            false => Some(Operation::Create {
                name,
                from: order.from,
            }),
        };
        if let Some(operation) = operation {
            self.enqueue(operation).map_err(refused)?;
        }
        // On its branch already; otherwise the new state of the repository does it.
        self.begin_the_message();
        self.leave_the_task(&order.card.key);
        Ok(())
    }

    fn leave_the_task(&self, key: &str) {
        // A tab that is not there is closed already.
        let _ = self.host.native_views.close(PAGE.into(), key.to_owned());
    }
}

/// What the tab of an issue asks: the plugin, or a source of a test.
pub trait TaskSource: Send + Sync {
    fn opening(&self, key: &str) -> BoxFuture<'static, Result<Opening, Trouble>>;

    fn open(&self, order: Order) -> BoxFuture<'static, Result<(), Message>>;

    /// Shows the list of what a new branch begins from, or of the steps of the issue.
    fn choose(&self, list: &'static str, key: &str);

    /// Closes the tab.
    fn leave(&self, key: &str);
}

struct OfThePlugin(Arc<Git>);

pub(crate) fn source(git: &Arc<Git>) -> Arc<dyn TaskSource> {
    Arc::new(OfThePlugin(git.clone()))
}

impl TaskSource for OfThePlugin {
    fn opening(&self, key: &str) -> BoxFuture<'static, Result<Opening, Trouble>> {
        let (git, key) = (self.0.clone(), key.to_owned());
        Box::pin(async move { git.opening(&key).await })
    }

    fn open(&self, order: Order) -> BoxFuture<'static, Result<(), Message>> {
        let git = self.0.clone();
        Box::pin(async move { git.open_the_task(order).await })
    }

    fn choose(&self, list: &'static str, key: &str) {
        let _ = self.0.show_the_list(list, Some(key.to_owned()));
    }

    fn leave(&self, key: &str) {
        self.0.leave_the_task(key);
    }
}

/// The steps of an issue as a list shows them: `Start Progress`, and the state they lead to.
pub(crate) fn shown(step: &Step) -> (String, Option<String>) {
    let leads = (step.status != step.title && !step.status.is_empty()).then(|| step.status.clone());
    (step.title.clone(), leads)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn card(title: &str) -> Card {
        Card {
            key: "SHOP-12".into(),
            title: title.into(),
            ..Card::default()
        }
    }

    #[test]
    fn r33_rn116_the_name_of_a_branch() {
        let pay = card("Pay by card (new), 2nd try!");
        assert_eq!(branch_of("{key}", &pay), "SHOP-12");
        assert_eq!(
            branch_of("feature/{key}-{title}", &pay),
            "feature/SHOP-12-pay-by-card-new-2nd-try"
        );
        assert_eq!(
            branch_of("{key}-{title}", &card("Оплата картой")),
            "SHOP-12-оплата-картой"
        );
        assert_eq!(branch_of("{key}-{title}", &card("…")), "SHOP-12");
        assert_eq!(
            branch_of("", &pay),
            "SHOP-12",
            "a setting that says nothing"
        );
        assert_eq!(branch_of("my {key}", &pay), "my-SHOP-12");
        let long = card(&"word ".repeat(40));
        let name = branch_of("{title}", &long);
        assert!(
            name.chars().count() <= IN_A_NAME && name.ends_with("-word"),
            "{name}"
        );
        let one = card(&"w".repeat(80));
        assert_eq!(branch_of("{title}", &one).len(), 80, "a word is not cut");
    }

    #[test]
    fn r33_gt203_the_words_of_a_message() {
        assert_eq!(
            filled("{key} {title}", "SHOP-12", "Pay by card"),
            "SHOP-12 Pay by card"
        );
        assert_eq!(filled("[{key}] ", "SHOP-12", "Pay"), "[SHOP-12] ");
        assert_eq!(
            filled("{title}", "SHOP-12", "The {key} of a door"),
            "The {key} of a door"
        );
    }

    #[test]
    fn r33_rn116_a_task_is_kept_once_and_a_branch_has_one() {
        let task = |key: &str, branch: &str| Task {
            key: key.into(),
            title: String::new(),
            address: String::new(),
            branch: branch.into(),
        };
        let tasks = with(task("A-1", "one"), Vec::new());
        let tasks = with(task("A-2", "two"), tasks);
        let tasks = with(task("A-1", "other"), tasks);
        assert_eq!(tasks, [task("A-1", "other"), task("A-2", "two")]);
        let tasks = with(task("A-3", "two"), tasks);
        assert_eq!(tasks, [task("A-3", "two"), task("A-1", "other")]);
        let mut many = Vec::new();
        for number in 0..REMEMBERED + 5 {
            many = with(task(&format!("A-{number}"), &number.to_string()), many);
        }
        assert_eq!(many.len(), REMEMBERED);
        let again: Vec<Task> = many
            .iter()
            .filter_map(|one| Task::read(&one.written()))
            .collect();
        assert_eq!(again, many);
        assert_eq!(Task::read(&json!({"key": "A-1"})), None);
    }
}
