//! The commits of the branch are made anew (G11, G12, docs/decisions/0197): another message, several commits as one, some
//! left out, another order. The window shows the plan ([`Rewrite`]), and `git rebase --interactive` does it with the list
//! of steps that is made of the plan. A new message is an object of git, which the step takes by its id: the rebase may
//! stop at a conflict and go on later, also from a terminal.

use webcyclone_plugin_api::{
    commands::Argument, diagnostics::Severity, errors::ApiError, manifest::Contribution,
    texts::Message,
};

use super::{
    BRANCH, COMMIT, ELEMENT, ON_A_COMMIT, ON_ONE_COMMIT, Rewritten, Step, Way, command,
    confirmation, pick, shown, text, words,
};
use crate::{
    Git,
    branch_tree::HEAD,
    commit::{WINDOW as COMMIT_WINDOW, WindowTab},
    failure::{Failure, Reason},
    log::commands::WINDOW,
    operations::{Operation, Told},
    repository::{Head, Operation as InProgress},
    run::{Access, GitRun},
};

pub const EDIT_MESSAGE: &str = "git.log-edit-message";
pub const SQUASH: &str = "git.log-squash";
pub const DROP: &str = "git.log-drop";
pub const INTERACTIVE: &str = "git.log-rebase-interactively";
/// The changes of the window Commit go to a commit: its message begins with `fixup!` or `squash!`.
pub const FIXUP: &str = "git.log-fixup";
pub const SQUASH_INTO: &str = "git.log-squash-into";
/// The question before commits are dropped, and its command.
pub const CONFIRM_DROP: &str = "git.confirm-drop";
pub const DROP_CONFIRMED: &str = "git.drop-confirmed";
pub(super) const COMMANDS: [&str; 7] = [
    EDIT_MESSAGE,
    SQUASH,
    DROP,
    DROP_CONFIRMED,
    INTERACTIVE,
    FIXUP,
    SQUASH_INTO,
];

/// The tab with the plan; the conditions see it as `tool-window-tab`.
pub const REWRITE_TAB: &str = "rewrite";
/// Its commands: the start, the plan as it was, the commands of git, what becomes of the selected commit and its place.
pub const START: &str = "git.rewrite-start";
pub const RESET: &str = "git.rewrite-reset";
pub const SHOW_COMMANDS: &str = "git.rewrite-show-commands";
pub const UP: &str = "git.rewrite-up";
pub const DOWN: &str = "git.rewrite-down";
pub const OF_THE_PLAN: [&str; 11] = [
    START,
    RESET,
    SHOW_COMMANDS,
    UP,
    DOWN,
    Act::Pick.command(),
    Act::Reword.command(),
    Act::Squash.command(),
    Act::Fixup.command(),
    Act::Stop.command(),
    Act::Drop.command(),
];
const IN_THE_PLAN: &str = "tool-window == git.log && tool-window-tab == rewrite";

const COMMITS: &str = "commits";
/// Nothing is made anew while a rebase, a merge or a pick of the person waits.
const WAITING: &str = "git.rewrite-while-waiting";

/// What becomes of a commit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
    Pick,
    Reword,
    /// One commit with the one before it, with the messages of both.
    Squash,
    /// The same with the message of the one before it.
    Fixup,
    /// The rebase stops after it, for a person to change it.
    Stop,
    Drop,
}

impl Act {
    pub const ALL: [Self; 6] = [
        Self::Pick,
        Self::Reword,
        Self::Squash,
        Self::Fixup,
        Self::Stop,
        Self::Drop,
    ];

    pub const fn command(self) -> &'static str {
        match self {
            Self::Pick => "git.rewrite-pick",
            Self::Reword => "git.rewrite-reword",
            Self::Squash => "git.rewrite-squash",
            Self::Fixup => "git.rewrite-fixup",
            Self::Stop => "git.rewrite-stop",
            Self::Drop => "git.rewrite-drop",
        }
    }

    /// Its commit goes into the one before it.
    pub fn joins(self) -> bool {
        matches!(self, Self::Squash | Self::Fixup)
    }
}

/// A commit of the plan.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub commit: String,
    pub subject: String,
    /// The whole message as it is.
    pub message: String,
    pub act: Act,
    /// What the person wrote instead; of a commit that others go into the message of all of them.
    pub written: Option<String>,
}

/// What the plan is about.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// One message: of a commit, or of several that become one.
    Message,
    Drop,
    /// The whole list.
    List,
}

/// The commits of the branch from one of them on, the oldest first, and what becomes of each.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rewrite {
    pub kind: Kind,
    /// The parent of the oldest one; `None` for the first commit of the project.
    pub base: Option<String>,
    /// The last commit of the branch when the plan was made.
    pub head: String,
    pub entries: Vec<Entry>,
    /// How many of them a server has.
    pub pushed: usize,
}

/// A step of the rebase.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Line {
    Pick(String),
    Fixup(String),
    Drop(String),
    /// The commit that the steps before made gets this message.
    Message(String),
    Break,
}

impl Rewrite {
    /// The commit that the one at `at` is in once it is made anew; `None` for a dropped one, and for one that has nothing
    /// before it to go into.
    pub fn head_of(&self, at: usize) -> Option<usize> {
        if self.entries.get(at)?.act == Act::Drop {
            return None;
        }
        let mut before = (0..=at).rev();
        before.find(|&at| {
            let act = self.entries[at].act;
            !act.joins() && act != Act::Drop
        })
    }

    /// The ones that go into the commit at `head`.
    fn joined(&self, head: usize) -> impl Iterator<Item = &Entry> {
        let after = self.entries.iter().skip(head + 1);
        let its = after.take_while(|entry| entry.act.joins() || entry.act == Act::Drop);
        its.filter(|entry| entry.act != Act::Drop)
    }

    /// The message of the commit at `head` when it is not the one it has: the person may write it.
    pub fn message(&self, head: usize) -> Option<String> {
        let entry = self.entries.get(head)?;
        if let Some(written) = &entry.written {
            return Some(written.clone());
        }
        let squashed = self.joined(head).filter(|entry| entry.act == Act::Squash);
        let squashed: Vec<&str> = squashed.map(|entry| entry.message.trim()).collect();
        if squashed.is_empty() && entry.act != Act::Reword {
            return None;
        }
        let mut all = vec![entry.message.trim()];
        all.extend(squashed);
        Some(all.join("\n\n"))
    }

    pub fn write(&mut self, head: usize, message: &str) {
        if let Some(entry) = self.entries.get_mut(head) {
            entry.written = Some(message.to_owned());
        }
    }

    /// Chooses what becomes of a commit; `false` when there is nothing before it that it could go into.
    pub fn choose(&mut self, at: usize, act: Act) -> bool {
        let Some(was) = self.entries.get(at).map(|entry| entry.act) else {
            return false;
        };
        self.entries[at].act = act;
        if !self.is_possible() {
            self.entries[at].act = was;
            return false;
        }
        // A message of several is written again when other ones go into the commit.
        for entry in &mut self.entries {
            entry.written = None;
        }
        true
    }

    /// Changes the places of a commit and of the one before it, or after it; the new place.
    pub fn move_by(&mut self, at: usize, down: bool) -> Option<usize> {
        let to = match down {
            true => Some(at + 1).filter(|to| *to < self.entries.len())?,
            false => at.checked_sub(1)?,
        };
        self.entries.swap(at, to);
        if !self.is_possible() {
            self.entries.swap(at, to);
            return None;
        }
        Some(to)
    }

    /// Every commit that goes into another one has it.
    fn is_possible(&self) -> bool {
        let mut left = self.entries.iter().filter(|entry| entry.act != Act::Drop);
        left.next().is_none_or(|first| !first.act.joins())
    }

    /// The steps of the rebase.
    pub fn lines(&self) -> Vec<Line> {
        let mut lines = Vec::new();
        // What is done once the commit has everything that goes into it.
        let mut after: Vec<Line> = Vec::new();
        for (at, entry) in self.entries.iter().enumerate() {
            let commit = entry.commit.clone();
            match entry.act {
                Act::Drop => lines.push(Line::Drop(commit)),
                Act::Squash | Act::Fixup => lines.push(Line::Fixup(commit)),
                Act::Pick | Act::Reword | Act::Stop => {
                    lines.append(&mut after);
                    lines.push(Line::Pick(commit));
                    let message = self.message(at);
                    let is_other = |message: &String| message.trim() != entry.message.trim();
                    let is_joined = self.joined(at).any(|entry| entry.act == Act::Squash);
                    let message = message.filter(|it| is_joined || is_other(it));
                    after.extend(message.map(Line::Message));
                    if entry.act == Act::Stop {
                        after.push(Line::Break);
                    }
                }
            }
        }
        lines.append(&mut after);
        lines
    }

    /// The commits become what they are already.
    fn changes_nothing(&self, order: &[String]) -> bool {
        let lines = self.lines().into_iter();
        let picks: Option<Vec<String>> = lines
            .map(|line| match line {
                Line::Pick(commit) => Some(commit),
                _ => None,
            })
            .collect();
        picks.is_some_and(|picks| picks == order)
    }

    /// A message that has nothing but spaces: git makes no commit without one.
    pub fn has_an_empty_message(&self) -> bool {
        let lines = self.lines();
        lines
            .iter()
            .any(|line| matches!(line, Line::Message(text) if text.trim().is_empty()))
    }

    /// The commits `chosen` become one, at the place of the oldest of them.
    fn squash(&mut self, chosen: &[String]) {
        let (mut its, others): (Vec<Entry>, Vec<Entry>) = std::mem::take(&mut self.entries)
            .into_iter()
            .partition(|entry| chosen.contains(&entry.commit));
        for entry in its.iter_mut().skip(1) {
            entry.act = Act::Squash;
        }
        // The oldest one is the first of the plan: it begins at it.
        its.extend(others);
        self.entries = its;
    }

    /// A commit `fixup! <subject>` or `squash! <subject>` goes after the one with this subject, as `--autosquash` of git
    /// does it.
    fn arrange(&mut self) {
        let mut arranged: Vec<Entry> = Vec::with_capacity(self.entries.len());
        for mut entry in std::mem::take(&mut self.entries) {
            let marks = [("fixup! ", Act::Fixup), ("squash! ", Act::Squash)];
            let mark = marks.iter().find_map(|(mark, act)| {
                let subject = entry.subject.strip_prefix(mark)?;
                Some((subject.to_owned(), *act))
            });
            let place = mark.and_then(|(subject, act)| {
                let at = arranged.iter().position(|it| it.subject == subject)?;
                Some((at, act))
            });
            let Some((at, act)) = place else {
                arranged.push(entry);
                continue;
            };
            entry.act = act;
            // After the ones that go into it already.
            let its = arranged[at + 1..].iter();
            let its = its.take_while(|entry| entry.act.joins()).count();
            arranged.insert(at + 1 + its, entry);
        }
        self.entries = arranged;
    }
}

/// The list of steps as `git rebase --interactive` reads it; `messages` are the ids of the objects with the messages, in
/// the order of the steps.
pub fn todo(lines: &[Line], messages: &[String]) -> String {
    let mut messages = messages.iter();
    let lines = lines.iter().map(|line| match line {
        Line::Pick(commit) => format!("pick {commit}\n"),
        Line::Fixup(commit) => format!("fixup {commit}\n"),
        Line::Drop(commit) => format!("drop {commit}\n"),
        Line::Message(_) => {
            let message = messages.next().map_or("", String::as_str);
            format!(
                "exec git cat-file blob {message} | git commit --amend --allow-empty --quiet -F -\n"
            )
        }
        Line::Break => "break\n".to_owned(),
    });
    lines.collect()
}

/// The same for a person, with the messages in it: what View Git Commands shows.
pub fn shown_commands(rewrite: &Rewrite) -> String {
    let base = rewrite.base.as_deref().map_or("--root", shown);
    let mut commands = format!("git rebase --interactive {base}\n");
    for line in rewrite.lines() {
        let line = match &line {
            Line::Pick(commit) => format!("pick {}", shown(commit)),
            Line::Fixup(commit) => format!("fixup {}", shown(commit)),
            Line::Drop(commit) => format!("drop {}", shown(commit)),
            Line::Message(text) => {
                let subject = text.trim().lines().next().unwrap_or_default();
                format!("reword \"{subject}\"")
            }
            Line::Break => "break".to_owned(),
        };
        commands.push_str(&line);
        commands.push('\n');
    }
    commands
}

pub(super) fn contributions() -> Vec<Contribution> {
    let of_one =
        |id: &str, title: &str| command(id, title, Some(ON_ONE_COMMIT), &[(ELEMENT, false)]);
    let of_several = |id: &str, title: &str, condition: &str| {
        let parameters = [(ELEMENT, false), (pick::ELEMENTS, false)];
        command(id, title, Some(condition), &parameters)
    };
    let of_the_plan = |id: &str, title: &str| command(id, title, Some(IN_THE_PLAN), &[]);
    let on_several = format!("{ON_A_COMMIT} && several-elements");
    vec![
        of_one(EDIT_MESSAGE, "commands.log-edit-message"),
        of_several(SQUASH, "commands.log-squash", &on_several),
        of_several(DROP, "commands.log-drop", ON_A_COMMIT),
        of_one(INTERACTIVE, "commands.log-rebase-interactively"),
        of_one(FIXUP, "commands.log-fixup"),
        of_one(SQUASH_INTO, "commands.log-squash-into"),
        command(
            DROP_CONFIRMED,
            "commands.drop-confirmed",
            None,
            &[(COMMITS, true)],
        ),
        confirmation(
            CONFIRM_DROP,
            "history.drop.title",
            "history.drop.question",
            "history.drop.button",
            DROP_CONFIRMED,
        ),
        of_the_plan(START, "commands.rewrite-start"),
        of_the_plan(RESET, "commands.rewrite-reset"),
        of_the_plan(SHOW_COMMANDS, "commands.rewrite-show-commands"),
        of_the_plan(UP, "commands.rewrite-up"),
        of_the_plan(DOWN, "commands.rewrite-down"),
        of_the_plan(Act::Pick.command(), "commands.rewrite-pick"),
        of_the_plan(Act::Reword.command(), "commands.rewrite-reword"),
        of_the_plan(Act::Squash.command(), "commands.rewrite-squash"),
        of_the_plan(Act::Fixup.command(), "commands.rewrite-fixup"),
        of_the_plan(Act::Stop.command(), "commands.rewrite-stop"),
        of_the_plan(Act::Drop.command(), "commands.rewrite-drop"),
    ]
}

/// The outcomes that have Undo: the branch goes back.
pub(super) const WITH_THE_WAY_BACK: [&str; 3] = [
    "git.message-edited",
    "git.commits-dropped",
    "git.rebased-interactively",
];

pub(super) const NOTIFICATIONS: [(&str, &str, Severity); 8] = [
    (
        "git.message-edited",
        "outcomes.message-edited",
        Severity::Information,
    ),
    (
        "git.commits-dropped",
        "outcomes.commits-dropped",
        Severity::Information,
    ),
    (
        "git.rebased-interactively",
        "outcomes.rebased-interactively",
        Severity::Information,
    ),
    (
        "git.rebase-stopped",
        "outcomes.rebase-stopped",
        Severity::Information,
    ),
    (
        "git.nothing-to-rewrite",
        "outcomes.nothing-to-rewrite",
        Severity::Information,
    ),
    (
        "git.rewrite-a-merge",
        "outcomes.rewrite-a-merge",
        Severity::Warning,
    ),
    (
        "git.squash-several",
        "outcomes.squash-several",
        Severity::Warning,
    ),
    (WAITING, "outcomes.rewrite-while-waiting", Severity::Warning),
];

impl Git {
    /// Runs a command that makes commits anew; `None` for another one.
    pub(super) async fn rewrite_command(
        &self,
        command: &str,
        arguments: &[Argument],
    ) -> Option<Result<(), ApiError>> {
        let kind = match command {
            EDIT_MESSAGE | SQUASH => Kind::Message,
            DROP | DROP_CONFIRMED => Kind::Drop,
            INTERACTIVE => Kind::List,
            FIXUP | SQUASH_INTO => return Some(self.commit_into(command, arguments).await),
            _ => return None,
        };
        let commits = match command {
            DROP_CONFIRMED => {
                let commits = text(arguments, COMMITS).unwrap_or_default();
                commits.split(' ').map(str::to_owned).collect()
            }
            SQUASH | DROP => pick::commits_of(arguments),
            _ => text(arguments, ELEMENT).into_iter().collect(),
        };
        if command == SQUASH && commits.len() < 2 {
            return Some(self.say("git.squash-several"));
        }
        let mut full = Vec::with_capacity(commits.len());
        for commit in commits {
            full.extend(self.commit_named(commit).await);
        }
        if full.is_empty() {
            return Some(self.say("git.no-commit-selected"));
        }
        let planned = match self.plan(kind, &full).await {
            Ok(Ok(planned)) => planned,
            Ok(Err(told)) => {
                self.tell(told);
                return Some(Ok(()));
            }
            Err(failure) => {
                let commits = full;
                let step = Step::Pick {
                    pick: pick::Pick::Take,
                    commits,
                };
                self.tell(self.failed(&failure, &Operation::History(step)));
                return Some(Ok(()));
            }
        };
        Some(self.do_or_show(command, planned, &full))
    }

    fn do_or_show(
        &self,
        command: &str,
        mut planned: Rewrite,
        commits: &[String],
    ) -> Result<(), ApiError> {
        match command {
            EDIT_MESSAGE => {
                // The plan begins at the commit.
                planned.entries[0].act = Act::Reword;
            }
            SQUASH => planned.squash(commits),
            DROP | DROP_CONFIRMED => {
                for entry in &mut planned.entries {
                    if commits.contains(&entry.commit) {
                        entry.act = Act::Drop;
                    }
                }
            }
            _ => planned.arrange(),
        }
        match command {
            DROP => {
                let subjects = planned.entries.iter().filter(|it| it.act == Act::Drop);
                let subjects: Vec<&str> = subjects.map(|entry| entry.subject.as_str()).collect();
                let texts = words(&[
                    ("current", &self.branch_or_head()),
                    ("count", &commits.len().to_string()),
                    (
                        COMMITS,
                        &crate::commit::commands::shown_files(&subjects_of(&subjects)),
                    ),
                    ("pushed", &planned.pushed.to_string()),
                ]);
                let arguments = vec![Argument::new(COMMITS, commits.join(" "))];
                let dialogs = &self.host.dialogs;
                dialogs.confirm(CONFIRM_DROP.into(), texts, arguments)
            }
            DROP_CONFIRMED => self.start_rewrite(planned),
            _ => {
                self.log.ask_rewrite(planned);
                self.host.tool_windows.show(WINDOW.into(), true)
            }
        }
    }

    /// The plan goes into the queue of the operations.
    pub(crate) fn start_rewrite(&self, planned: Rewrite) -> Result<(), ApiError> {
        self.step(Step::Rewrite(Box::new(planned)))
    }

    /// The commits of the branch from the oldest of `commits` on, as they are; what the person is told when they cannot be
    /// made anew.
    async fn plan(&self, kind: Kind, commits: &[String]) -> Result<Result<Rewrite, Told>, Failure> {
        let now = self.read_snapshot_now().await;
        if now.as_ref().is_some_and(|now| now.operation.is_some()) {
            return Ok(Err(Told::new(WAITING)));
        }
        let now = now.map(|now| now.head);
        let Some(head) = now.as_ref().and_then(Head::commit).map(str::to_owned) else {
            return Ok(Err(Told::new("git.no-commit-selected")));
        };
        for commit in commits {
            if self.count(&[commit, &format!("^{head}")]).await? > 0 {
                return Ok(Err(Told::new("git.not-on-the-branch")
                    .with(BRANCH, self.branch_or_head())
                    .with(COMMIT, shown(commit))));
            }
        }
        // The one that none of the others is before.
        let mut oldest = &commits[0];
        for commit in commits {
            if self.count(&[oldest, &format!("^{commit}")]).await? > 0 {
                oldest = commit;
            }
        }
        let base = self.commit_named(format!("{oldest}^")).await;
        let without = base.as_ref().map(|base| format!("^{base}"));
        let mut log = vec![
            "log",
            "-z",
            "--reverse",
            "--topo-order",
            "--format=%H%x00%P%x00%s%x00%B",
            head.as_str(),
        ];
        log.extend(without.as_deref());
        log.push("--");
        let read = self.read_git(&log).await?;
        let read = String::from_utf8_lossy(&read).into_owned();
        let fields: Vec<&str> = read.split('\0').collect();
        let mut entries = Vec::new();
        for fields in fields.as_chunks::<4>().0 {
            if fields[1].contains(' ') {
                return Ok(Err(
                    Told::new("git.rewrite-a-merge").with(COMMIT, shown(fields[0]))
                ));
            }
            entries.push(Entry {
                commit: fields[0].to_owned(),
                subject: fields[2].to_owned(),
                message: fields[3].trim_end().to_owned(),
                act: Act::Pick,
                written: None,
            });
        }
        let mut only_here = vec![head.as_str()];
        only_here.extend(without.as_deref());
        only_here.extend(["--not", "--remotes"]);
        let only_here = self.count(&only_here).await?;
        Ok(Ok(Rewrite {
            kind,
            base,
            head: head.clone(),
            pushed: entries.len().saturating_sub(only_here),
            entries,
        }))
    }

    /// Fixup… and Squash Into…: the window Commit gets a message that names the commit; a rebase joins them later.
    async fn commit_into(&self, command: &str, arguments: &[Argument]) -> Result<(), ApiError> {
        let named = match text(arguments, ELEMENT) {
            Some(name) => self.commit_named(name).await,
            None => None,
        };
        let Some(commit) = named else {
            return self.say("git.no-commit-selected");
        };
        let subject = self.read_git(&["log", "-1", "--format=%s", &commit]).await;
        let subject = subject.unwrap_or_default();
        let subject = String::from_utf8_lossy(&subject).trim().to_owned();
        let mark = match command {
            FIXUP => "fixup!",
            _ => "squash!",
        };
        self.commit.put_message(&format!("{mark} {subject}"));
        self.commit.ask_to_show(WindowTab::Commit);
        self.host.tool_windows.show(COMMIT_WINDOW.into(), true)
    }

    /// The operation: the commits are made anew by the plan.
    pub(super) async fn rewrite(
        &self,
        operation: &Operation,
        planned: &Rewrite,
    ) -> Result<Told, Failure> {
        let now = self.read_snapshot_now().await;
        // It may have begun since the plan was made. The rebase that is aborted below is the one that begins here, never
        // one of the person, whose resolved conflicts would be lost.
        if now.as_ref().is_some_and(|now| now.operation.is_some()) {
            return Ok(Told::new(WAITING));
        }
        let now = now.map(|now| now.head);
        let now = now.as_ref().and_then(Head::commit);
        if now != Some(planned.head.as_str()) {
            return Ok(Told::new("git.branch-moved").with(BRANCH, self.branch_or_head()));
        }
        let base = planned.base.as_ref().map(|base| format!("^{base}"));
        let mut order = vec![
            "rev-list",
            "--reverse",
            "--topo-order",
            planned.head.as_str(),
        ];
        order.extend(base.as_deref());
        let order = self.read_git(&order).await?;
        let order = String::from_utf8_lossy(&order);
        let order: Vec<String> = order.lines().map(str::to_owned).collect();
        if planned.changes_nothing(&order) {
            return Ok(Told::new("git.nothing-to-rewrite"));
        }
        let lines = planned.lines();
        let ran = match lines.as_slice() {
            // Only the last commit, with another message: nothing else moves, the index stays.
            [Line::Pick(commit), Line::Message(message)] if *commit == planned.head => {
                let arguments = ["commit", "--amend", "--only", "--allow-empty", "-F", "-"];
                let run = GitRun::new(Access::Write, arguments).with_input(message.as_bytes());
                self.run_git_as(operation, run).await
            }
            lines => {
                self.rebase_by(operation, planned.base.as_deref(), lines)
                    .await
            }
        };
        if let Err(failure) = ran {
            // A hook refused a message, or git did not begin: the branch stays as it was. A conflict waits for a person.
            if !matches!(failure.reason, Reason::Conflict { .. }) && self.is_rebasing().await {
                let _ = self.git(operation, &["rebase", "--abort"]).await;
            }
            return Err(failure);
        }
        if self.is_rebasing().await {
            return Ok(Told::new("git.rebase-stopped"));
        }
        Ok(self.rewritten(planned).await)
    }

    async fn is_rebasing(&self) -> bool {
        let now = self.read_snapshot_now().await;
        now.and_then(|now| now.operation) == Some(InProgress::Rebase)
    }

    /// The branch may go back, and the person is told what was done.
    async fn rewritten(&self, planned: &Rewrite) -> Told {
        // Read now: what the plugin knew last may be of the middle of the rebase, when HEAD was on no branch.
        let now = self.read_snapshot_now().await.map(|now| now.head);
        let branch = match &now {
            Some(Head::Branch { name, .. }) => Some(name.clone()),
            _ => None,
        };
        if let Some(after) = now.as_ref().and_then(Head::commit) {
            *self.branching.rewritten() = Some(Rewritten {
                branch: branch.clone(),
                before: planned.head.clone(),
                after: after.to_owned(),
                way: Way::Keep,
                message: None,
            });
        }
        let dropped = planned.entries.iter().filter(|it| it.act == Act::Drop);
        let id = match planned.kind {
            Kind::Message => "git.message-edited",
            Kind::Drop => "git.commits-dropped",
            Kind::List => "git.rebased-interactively",
        };
        Told::new(id)
            .with("current", branch.as_deref().unwrap_or(HEAD))
            .with("count", dropped.count().to_string())
    }

    async fn rebase_by(
        &self,
        operation: &Operation,
        base: Option<&str>,
        lines: &[Line],
    ) -> Result<crate::run::Output, Failure> {
        let mut messages = Vec::new();
        for line in lines {
            if let Line::Message(message) = line {
                let run = GitRun::new(Access::Write, ["hash-object", "-w", "--stdin"]);
                let run = run.with_input(message.as_bytes());
                let object = self.run_git_as(operation, run).await?;
                messages.push(String::from_utf8_lossy(&object.stdout).trim().to_owned());
            }
        }
        let arguments = [
            "rebase",
            "--interactive",
            "--no-rebase-merges",
            "--autostash",
            "--no-autosquash",
            "--empty=keep",
            base.unwrap_or("--root"),
        ];
        let run = GitRun {
            // git runs the "editor" in a shell with the file of the list after it.
            environment: vec![
                (
                    "GIT_SEQUENCE_EDITOR".into(),
                    "printf %s \"$WEBCYCLONE_TODO\" >".into(),
                ),
                ("WEBCYCLONE_TODO".into(), todo(lines, &messages)),
            ],
            ..GitRun::new(Access::Write, arguments)
        };
        self.run_git_as(operation, run).await
    }
}

fn subjects_of(subjects: &[&str]) -> Vec<String> {
    subjects
        .iter()
        .map(|subject| (*subject).to_owned())
        .collect()
}

/// What the status item says meanwhile.
pub(super) fn progress(planned: &Rewrite) -> Message {
    let base = planned.base.as_deref().map_or(HEAD, shown);
    Message::new("progress.rebase").with(BRANCH, base)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plan(entries: &[(&str, Act)]) -> Rewrite {
        let entries = entries.iter().map(|(commit, act)| Entry {
            commit: (*commit).to_owned(),
            subject: format!("subject {commit}"),
            message: format!("subject {commit}\n\nbody {commit}"),
            act: *act,
            written: None,
        });
        Rewrite {
            kind: Kind::List,
            base: Some("base".into()),
            head: "head".into(),
            entries: entries.collect(),
            pushed: 0,
        }
    }

    fn acts(plan: &Rewrite) -> String {
        let entries = plan.entries.iter();
        let acts = entries.map(|entry| format!("{}:{:?}", entry.commit, entry.act));
        acts.collect::<Vec<_>>().join(" ")
    }

    /// G11, G12: the steps of a plan: a commit gets its message once all that go into it are there, and the rebase stops
    /// after that; a commit that is dropped is named, as a configuration of git may ask for it.
    #[test]
    fn g11_g12_the_steps_of_a_plan() {
        use Act::{Drop, Fixup, Pick, Reword, Squash, Stop};
        let mut planned = plan(&[
            ("a", Pick),
            ("b", Fixup),
            ("c", Reword),
            ("d", Stop),
            ("e", Drop),
            ("f", Squash),
            ("g", Pick),
        ]);
        let of = |commit: &str| commit.to_owned();
        let joined = "subject d\n\nbody d\n\nsubject f\n\nbody f";
        let steps = [
            Line::Pick(of("a")),
            Line::Fixup(of("b")),
            Line::Pick(of("c")),
            Line::Pick(of("d")),
            Line::Drop(of("e")),
            Line::Fixup(of("f")),
            Line::Message(of(joined)),
            Line::Break,
            Line::Pick(of("g")),
        ];
        assert_eq!(planned.lines(), steps, "c has the message it had");
        assert_eq!(planned.message(3).as_deref(), Some(joined));
        assert_eq!(planned.message(0), None, "a fixup leaves the message");
        planned.write(2, "another c");
        planned.write(3, " \n");
        assert!(planned.has_an_empty_message());
        let lines = planned.lines();
        assert_eq!(lines[3], Line::Message(of("another c")));
        let text = todo(&lines, &[of("1111"), of("2222")]);
        let amend = |id: &str| {
            format!("exec git cat-file blob {id} | git commit --amend --allow-empty --quiet -F -")
        };
        let expected = [
            of("pick a"),
            of("fixup b"),
            of("pick c"),
            amend("1111"),
            of("pick d"),
            of("drop e"),
            of("fixup f"),
            amend("2222"),
            of("break"),
            of("pick g"),
        ];
        assert_eq!(text.lines().collect::<Vec<_>>(), expected);
    }

    /// G12: what a person may choose: the first commit that is left has nothing to go into; a message that was written goes
    /// when the commits of it change.
    #[test]
    fn g12_what_becomes_of_a_commit() {
        use Act::{Drop, Fixup, Pick, Reword, Squash};
        let mut planned = plan(&[("a", Pick), ("b", Pick), ("c", Pick)]);
        assert!(!planned.choose(0, Squash) && !planned.choose(0, Fixup));
        assert!(!planned.choose(9, Drop));
        assert!(planned.choose(1, Reword));
        planned.write(1, "written");
        assert!(planned.choose(2, Fixup));
        assert_eq!(planned.message(1).as_deref(), Some("subject b\n\nbody b"));
        assert_eq!(
            [0, 1, 2].map(|at| planned.head_of(at)),
            [Some(0), Some(1), Some(1)]
        );
        assert!(planned.choose(0, Drop));
        assert!(!planned.choose(1, Drop), "c would have nothing before it");
        assert_eq!(planned.head_of(0), None);
        // The places change, but not so that a commit has nothing to go into.
        assert_eq!(planned.move_by(1, true), None);
        assert_eq!(planned.move_by(0, false), None);
        assert_eq!(planned.move_by(2, true), None);
        assert_eq!(planned.move_by(0, true), Some(1));
        assert_eq!(acts(&planned), "b:Reword a:Drop c:Fixup");
        assert_eq!(planned.head_of(2), Some(0));
    }

    /// G11, GT-104: the chosen commits become one at the place of the oldest, with the messages of all of them.
    #[test]
    fn g11_gt104_several_commits_become_one() {
        let mut planned = plan(&[("a", Act::Pick), ("b", Act::Pick), ("c", Act::Pick)]);
        planned.squash(&["c".to_owned(), "a".to_owned()]);
        assert_eq!(acts(&planned), "a:Pick c:Squash b:Pick");
        let message = "subject a\n\nbody a\n\nsubject c\n\nbody c";
        assert_eq!(planned.message(0).as_deref(), Some(message));
    }

    /// G11, GT-105: the commits of Fixup… and Squash Into… stand after the ones they name, in their order.
    #[test]
    fn g11_gt105_a_fixup_goes_to_its_commit() {
        let mut planned = plan(&[
            ("a", Act::Pick),
            ("b", Act::Pick),
            ("c", Act::Pick),
            ("d", Act::Pick),
            ("e", Act::Pick),
        ]);
        planned.entries[2].subject = "squash! subject a".into();
        planned.entries[3].subject = "fixup! subject a".into();
        planned.entries[4].subject = "fixup! nobody".into();
        planned.arrange();
        assert_eq!(acts(&planned), "a:Pick c:Squash d:Fixup b:Pick e:Pick");
    }

    /// G12: a plan as it was changes nothing; another order does.
    #[test]
    fn g12_a_plan_that_changes_nothing() {
        let mut planned = plan(&[("a", Act::Pick), ("b", Act::Reword)]);
        let order = ["a", "b"].map(str::to_owned);
        assert!(planned.changes_nothing(&order), "the message is the same");
        planned.move_by(0, true);
        assert!(!planned.changes_nothing(&order));
        let commands = shown_commands(&planned);
        assert_eq!(commands, "git rebase --interactive base\npick b\npick a\n");
        planned.base = None;
        planned.write(0, "new\n\nbody");
        let expected = "git rebase --interactive --root\npick b\nreword \"new\"\npick a\n";
        assert_eq!(shown_commands(&planned), expected);
    }
}
