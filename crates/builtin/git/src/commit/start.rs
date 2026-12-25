//! What the message of a commit begins with (G39, GT-42, GT-44, docs/decisions/0196): the number of the task that the name
//! of the branch has — `feature/ABC-12` gives `ABC-12: ` —, by a pattern and a form of the person, and the template that
//! git was told (`commit.template`). A message that is still what it began with is an empty one.

use regex::Regex;
use webcyclone_plugin_api::{
    manifest::Contribution,
    settings::Setting,
    values::{Value, ValueKind},
};

use super::{Commit, State};
use crate::{
    Git,
    repository::{Head, Opened, Read, ReadError, Snapshot},
};

/// The regular expression of the number of a task in the name of a branch; empty, the message has none. With a group the
/// number is what the group has.
pub const PATTERN: &str = "git.task-pattern";
/// How the number stands in the message: [`TASK`] is the number.
pub const PREFIX: &str = "git.task-prefix";
const TASK: &str = "{task}";

/// What the message of the next commit begins with, and where the caret stands in it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Start {
    pub text: String,
    pub caret: usize,
}

pub(crate) fn settings() -> Vec<Contribution> {
    let text = |key: &str, default: &str, description_key: &str| {
        Contribution::from(Setting {
            key: key.into(),
            kind: ValueKind::Text,
            default: Value::Text(default.into()),
            description_key: description_key.into(),
            choices: Vec::new(),
            program: false,
        })
    };
    vec![
        text(PATTERN, "[A-Z][A-Z0-9]+-[0-9]+", "settings.task-pattern"),
        text(PREFIX, "{task}: ", "settings.task-prefix"),
    ]
}

/// The number of the task in the name of a branch. A pattern that is not one finds nothing.
fn task_of(branch: &str, pattern: &str) -> Option<String> {
    if pattern.trim().is_empty() {
        return None;
    }
    let found = Regex::new(pattern).ok()?.captures(branch)?;
    let task = found.get(1).or(found.get(0))?.as_str();
    (!task.is_empty()).then(|| task.to_owned())
}

impl Start {
    fn of(branch: Option<&str>, pattern: &str, prefix: &str, template: Option<&str>) -> Self {
        let task = branch.and_then(|branch| task_of(branch, pattern));
        let prefix = task.map(|task| prefix.replace(TASK, &task));
        let prefix = prefix.unwrap_or_default();
        let template = template.unwrap_or_default().trim_end();
        // A comment of the template stays a comment.
        let between = match template.starts_with('#') && !prefix.is_empty() {
            true => "\n",
            false => "",
        };
        Self {
            caret: prefix.len(),
            text: format!("{prefix}{between}{template}"),
        }
    }

    /// The message without the hints of the template: the lines that are a comment there. A line of the person that begins
    /// so stays.
    pub(crate) fn without_hints(&self, message: &str) -> String {
        let is_hint = |line: &str| line.starts_with('#') && self.text.lines().any(|of| of == line);
        if !message.lines().any(is_hint) {
            return message.to_owned();
        }
        let lines = message.lines().filter(|line| !is_hint(line));
        lines.collect::<Vec<_>>().join("\n")
    }

    /// Whether the person wrote nothing yet.
    pub(super) fn is_all_of(&self, message: &str) -> bool {
        let message = bare(&self.without_hints(message));
        message.is_empty() || message == bare(&self.without_hints(&self.text))
    }
}

/// A text without the spaces at the ends of its lines and the empty lines around it.
fn bare(text: &str) -> String {
    let lines: Vec<&str> = text.lines().map(str::trim_end).collect();
    lines.join("\n").trim().to_owned()
}

impl State {
    /// What the field begins with: the words of the task of the branch (R33, docs/decisions/0206) in the place of its number,
    /// then the template.
    fn beginning(&self) -> Start {
        let Some(words) = &self.put_by_task else {
            return self.start.clone();
        };
        let template = self.start.text.get(self.start.caret..);
        let template = template.unwrap_or_default();
        let between = match template.starts_with('#') {
            true => "\n",
            false => "",
        };
        Start {
            caret: words.len(),
            text: format!("{words}{between}{template}"),
        }
    }

    fn is_untouched(&self, message: &str) -> bool {
        self.start.is_all_of(message) || self.beginning().is_all_of(message)
    }

    /// The field has nothing of the person.
    pub fn is_blank(&self) -> bool {
        self.is_untouched(&self.message)
    }

    /// There is nothing to commit with. The words of a task are a message, its number alone is not.
    pub fn has_no_message(&self) -> bool {
        self.start.is_all_of(&self.message)
    }

    /// The field as it is before the person types.
    pub(super) fn begin(&mut self) {
        let Start { text, caret } = self.beginning();
        self.message = text;
        self.message_caret = Some(caret);
        self.message_version += 1;
    }

    /// Changes what the field begins with: a field where the person wrote nothing gets it, and so does the message that Amend
    /// gives back. The message of the last commit stays while it stands there.
    fn begin_otherwise(&mut self, change: impl FnOnce(&mut Self)) {
        let is_free = self.is_blank() && self.put_by_amend.is_none();
        let before = self.before_amend.as_deref();
        let is_before_free = before.is_some_and(|before| self.is_untouched(before));
        change(self);
        if is_before_free {
            self.before_amend = Some(self.beginning().text);
        }
        if is_free {
            self.begin();
        }
    }
}

impl Commit {
    /// What the message begins with now, such as on another branch: a field where the person wrote nothing gets it. What
    /// they emptied stays empty.
    pub fn set_start(&self, start: Start) {
        let mut state = self.lock();
        if state.start == start {
            return;
        }
        state.begin_otherwise(|state| state.start = start);
        self.changed(state);
    }

    /// The words of the task of the current branch stand at the beginning, and go with the task (R33); what the person typed
    /// stays.
    pub fn begin_with(&self, words: Option<String>) {
        let mut state = self.lock();
        if state.put_by_task != words {
            state.begin_otherwise(|state| state.put_by_task = words);
            self.changed(state);
        }
    }
}

/// The file of `commit.template`; none is told, or the owner of the configuration is somebody else.
fn template(opened: &Opened) -> Read<Option<std::path::PathBuf>> {
    let repository = opened.repository.to_thread_local();
    let config = repository.config_snapshot();
    let path = config.trusted_path("commit.template");
    let path = path.map_err(ReadError::of)?;
    Ok(path.map(|path| opened.location.workdir.join(path)))
}

impl Git {
    /// Reads what the message begins with for the branch of HEAD.
    pub(crate) async fn read_start(&self, snapshot: &Snapshot) {
        let branch = match &snapshot.head {
            Head::Branch { name, .. } | Head::Unborn { name } => Some(name.as_str()),
            Head::Detached { .. } => None,
        };
        let text = |key: &str| match self.host.settings.get(key.into()) {
            Ok(Value::Text(text)) => text,
            _ => String::new(),
        };
        let template = self.read_template().await;
        let (pattern, prefix) = (text(PATTERN), text(PREFIX));
        let start = Start::of(branch, &pattern, &prefix, template.as_deref());
        self.commit.set_start(start);
    }

    /// The text of the template. A project that nobody trusts could name any file of the person there.
    async fn read_template(&self) -> Option<String> {
        if !self.host.project.is_trusted() {
            return None;
        }
        let opened = self.state().repository.clone()?;
        let path = self.read.run(move |_| template(&opened)).await.ok()?;
        let path = path.ok().flatten()?.to_string_lossy().into_owned();
        self.host.documents.read(path).await.ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TASKS: &str = "[A-Z][A-Z0-9]+-[0-9]+";

    /// G39, GT-44: the number of the task as the pattern finds it, or its group; an empty or a wrong pattern finds none.
    #[test]
    fn g39_gt44_the_task_of_a_branch() {
        let of = |branch: &str| task_of(branch, TASKS);
        assert_eq!(of("feature/ABC-12").as_deref(), Some("ABC-12"));
        assert_eq!(of("PDU-3700-the-schedule").as_deref(), Some("PDU-3700"));
        assert_eq!(of("feature/abc-12"), None);
        assert_eq!(of("main"), None);
        assert_eq!(
            task_of("issue/77-x", "issue/([0-9]+)").as_deref(),
            Some("77")
        );
        assert_eq!(task_of("ABC-12", " "), None);
        assert_eq!(task_of("ABC-12", "[A-"), None);
        assert_eq!(task_of("ABC-12", "x*"), None, "nothing is no number");
    }

    /// G39, GT-42, GT-44: the message begins with the number in the form of the person, then comes the template; its hints
    /// are lines of their own.
    #[test]
    fn g39_gt42_what_a_message_begins_with() {
        let of = |branch: &str, template: Option<&str>| {
            let start = Start::of(Some(branch), TASKS, "{task}: ", template);
            (start.text, start.caret)
        };
        assert_eq!(of("main", None), (String::new(), 0));
        assert_eq!(of("ABC-12", None), ("ABC-12: ".into(), 8));
        assert_eq!(of("ABC-12", Some("\nWhy:\n")), ("ABC-12: \nWhy:".into(), 8));
        assert_eq!(
            of("ABC-12", Some("# What\n")),
            ("ABC-12: \n# What".into(), 8)
        );
        assert_eq!(of("main", Some("# What\n")), ("# What".into(), 0));
        let start = Start::of(Some("ABC-12"), TASKS, "[{task}] ", None);
        assert_eq!(start.text, "[ABC-12] ");
        assert_eq!(Start::of(None, TASKS, "{task}: ", None), Start::default());
    }

    /// G39: the hints of the template are no part of the message, and what it begins with is nothing yet.
    #[test]
    fn g39_a_message_that_only_begins_is_empty() {
        let start = Start::of(Some("ABC-12"), TASKS, "{task}: ", Some("# What\nWhy:"));
        let typed = "ABC-12: Fix\n# What\n# mine\nWhy: it broke";
        assert_eq!(
            start.without_hints(typed),
            "ABC-12: Fix\n# mine\nWhy: it broke"
        );
        assert!(!start.is_all_of(typed));
        for nothing in ["", " \n", &start.text, "ABC-12:\nWhy:", "# What"] {
            assert!(start.is_all_of(nothing), "{nothing:?}");
        }
        assert!(!start.is_all_of("ABC-12"));
    }

    /// G39 with G9: the message of an undone commit takes the place of what the field begins with, and stands above what the
    /// person typed; when the commit is there again, the field begins anew.
    #[test]
    fn g39_the_message_of_an_undone_commit() {
        let commit = Commit::new();
        commit.set_start(Start {
            text: "ABC-12: ".into(),
            caret: 8,
        });
        let message = || commit.lock().message.clone();
        commit.put_message("Undone");
        assert_eq!(message(), "Undone");
        commit.forget_message("Undone");
        assert_eq!(message(), "ABC-12: ");
        commit.set_message("ABC-12: Mine".into());
        commit.put_message("Undone");
        assert_eq!(message(), "Undone\n\nABC-12: Mine");
    }

    /// G39: another branch changes what the field begins with, not what the person typed or emptied.
    #[test]
    fn g39_gt44_the_field_follows_the_branch() {
        let commit = Commit::new();
        let begins = |text: &str| Start {
            text: text.into(),
            caret: text.len(),
        };
        let message = || commit.lock().message.clone();
        commit.set_start(begins("ABC-12: "));
        assert_eq!(message(), "ABC-12: ");
        commit.set_start(begins("ABC-13: "));
        assert_eq!(message(), "ABC-13: ");
        commit.set_message("ABC-13: Fix".into());
        commit.set_start(begins(""));
        assert_eq!(message(), "ABC-13: Fix");
        commit.set_message(String::new());
        commit.set_start(begins(""));
        assert_eq!(message(), "");
        commit.set_start(begins("ABC-12: "));
        commit.set_message(String::new());
        commit.set_start(begins("ABC-12: "));
        assert_eq!(message(), "", "the person emptied it");
    }
}
