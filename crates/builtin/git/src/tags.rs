//! Tags (G46, GT-117, GT-118, GT-119, docs/decisions/0195): New Tag… with a message, the push of a tag, and its deletion
//! here and on a server with the way back.
//!
//! - New Tag… asks for the name, the commit (HEAD) and the message, one field after another: Enter three times makes a tag
//!   on the last commit. Without a message the tag is only a name, with one git keeps who made it and when. A name that is
//!   there already moves to the commit after a question that says where it is now.
//! - A tag is deleted here at once, as nothing is lost with a name: Restore of the notification brings it back, a moved one
//!   goes back too. On a server it is deleted after a question, as others may use it, and the push carries what the server
//!   has (`--force-with-lease`); Restore sends the same object again.
//! - With several remotes a list asks which one.
//! - The setting `git.push-tags` sends tags after every push of a branch: the ones with a message at its commits, or all.

use std::{
    path::PathBuf,
    sync::{MutexGuard, PoisonError},
};

use webcyclone_plugin_api::{
    commands::{Argument, Command, Parameter},
    diagnostics::Severity,
    dialogs::{Confirmation, TextPrompt},
    errors::ApiError,
    manifest::Contribution,
    notifications::{Notification, NotificationAction},
    pick_lists::{PickAnchor, PickItem, PickList},
    search::CommandTarget,
    settings::{Setting, SettingChoice},
    texts::{Label, Message, MessageArgument},
    values::{Value, ValueKind},
};

use crate::{
    Git,
    actions::text,
    branch_tree::TAG,
    branches::{Branches, PushTarget, check_name, cleaned},
    failure::{Failure, Reason},
    log::ObjectId,
    operations::{Operation, Told},
    push::Order,
    report::{Pushed, push_report},
    repository::ReadError,
    run::{Access, GitRun, Target},
};

/// New Tag…, and the answers of its three fields.
pub const NEW: &str = "git.new-tag";
pub const NAMED: &str = "git.new-tag-named";
pub const AT: &str = "git.new-tag-at";
/// Makes a tag: `tag`, `commit` (HEAD without it) and `text`, the message.
pub const MAKE: &str = "git.make-tag";
pub const PUSH: &str = "git.push-tag";
pub const DELETE_THERE: &str = "git.delete-tag-on-server";
pub const RESTORE: &str = "git.restore-tag";
pub const RESTORE_THERE: &str = "git.restore-tag-on-server";
/// The answers to the questions.
pub const MOVE_CONFIRMED: &str = "git.move-tag-confirmed";
pub const DELETE_THERE_CONFIRMED: &str = "git.delete-tag-on-server-confirmed";

/// The fields, the questions, the list of the remotes.
pub const NAME: &str = "git.tag-name";
pub const COMMIT: &str = "git.tag-commit";
pub const MESSAGE: &str = "git.tag-message";
pub const CONFIRM_MOVE: &str = "git.confirm-move-tag";
pub const CONFIRM_THERE: &str = "git.confirm-delete-tag-on-server";
pub const REMOTES: &str = "git.tag-remotes";

/// Which tags go with a branch: `none`, `current`, `all`.
pub const WITH_A_BRANCH: &str = "git.push-tags";

const TAG_ARGUMENT: &str = "tag";
const COMMIT_ARGUMENT: &str = "commit";
const REMOTE_ARGUMENT: &str = "remote";
const MESSAGE_ARGUMENT: &str = "message";
const SEEN: &str = "seen";
const TEXT: &str = "text";

/// An operation of this module. The names are short: `v1.0`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Step {
    Make {
        name: String,
        /// The full id.
        commit: String,
        message: Option<String>,
        /// What the tag of this name is now, as the person saw it: it moves.
        over: Option<ObjectId>,
    },
    Delete {
        name: String,
    },
    Restore(Gone),
    Push {
        name: String,
        remote: String,
    },
    DeleteThere {
        name: String,
        remote: String,
    },
    RestoreThere {
        gone: Gone,
        remote: String,
    },
}

/// A tag that was deleted or moved.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Gone {
    pub name: String,
    /// What it named: a commit, or the object of a tag with a message.
    pub was: ObjectId,
    /// What it names since it was moved.
    pub is: Option<ObjectId>,
}

impl Step {
    fn name(&self) -> &str {
        match self {
            Self::Make { name, .. }
            | Self::Delete { name }
            | Self::Push { name, .. }
            | Self::DeleteThere { name, .. } => name,
            Self::Restore(gone) | Self::RestoreThere { gone, .. } => &gone.name,
        }
    }

    pub(crate) fn message(&self) -> Message {
        let key = match self {
            Self::Make { .. } => "progress.tag",
            Self::Delete { .. } => "tags.progress.delete",
            Self::Restore(_) => "tags.progress.restore",
            Self::Push { .. } => "tags.progress.push",
            Self::DeleteThere { .. } => "tags.progress.delete-there",
            Self::RestoreThere { .. } => "tags.progress.restore-there",
        };
        Message::new(key).with("tag", self.name())
    }

    pub(crate) fn is_of_the_network(&self) -> bool {
        matches!(
            self,
            Self::Push { .. } | Self::DeleteThere { .. } | Self::RestoreThere { .. }
        )
    }
}

/// The last deletions, for Restore of their notifications, each with its repository.
#[derive(Default)]
pub(crate) struct Deleted {
    here: Option<(Option<PathBuf>, Gone)>,
    on_server: Option<(Option<PathBuf>, Gone, String)>,
}

pub(crate) fn contributions() -> Vec<Contribution> {
    let given = |name: &str, required| Parameter {
        name: name.into(),
        kind: ValueKind::Text,
        required,
    };
    let command = |id: &str, title: &str, parameters: Vec<Parameter>| -> Contribution {
        Command {
            id: id.into(),
            title_key: title.into(),
            condition: None,
            parameters,
        }
        .into()
    };
    let field = |id: &str, title: &str, placeholder: &str, command: &str| -> Contribution {
        TextPrompt {
            id: id.into(),
            title_key: title.into(),
            placeholder_key: Some(placeholder.into()),
            command: command.into(),
        }
        .into()
    };
    let notification = |id: &str, severity, text: &str, actions| -> Contribution {
        Notification {
            id: id.into(),
            severity,
            text_key: text.into(),
            actions,
        }
        .into()
    };
    let restore = |command: &str| action("delete.restore", command);
    let (tag, remote) = (
        || given(TAG_ARGUMENT, true),
        || given(REMOTE_ARGUMENT, false),
    );
    let informs = Severity::Information;
    let choices = [
        ("none", "choices.push-tags.none"),
        ("current", "choices.push-tags.current"),
        ("all", "choices.push-tags.all"),
    ];
    let choices = choices.map(|(value, title)| SettingChoice {
        value: Value::Text(value.into()),
        title_key: title.into(),
    });
    vec![
        Setting {
            key: WITH_A_BRANCH.into(),
            kind: ValueKind::Text,
            default: Value::Text("none".into()),
            description_key: "settings.push-tags".into(),
            choices: choices.into(),
            program: false,
        }
        .into(),
        notification("git.tags-pushed", informs, "tags.pushed-too", Vec::new()),
        notification(
            "git.tags-not-pushed",
            Severity::Error,
            "tags.not-pushed",
            Vec::new(),
        ),
        command(NEW, "commands.new-tag", vec![given(COMMIT_ARGUMENT, false)]),
        command(
            NAMED,
            "commands.new-tag-named",
            vec![given(TEXT, true), given(COMMIT_ARGUMENT, false)],
        ),
        command(AT, "commands.new-tag-at", vec![given(TEXT, true), tag()]),
        command(
            MAKE,
            "commands.make-tag",
            vec![given(TEXT, true), tag(), given(COMMIT_ARGUMENT, false)],
        ),
        command(PUSH, "commands.push-tag", vec![tag(), remote()]),
        command(
            DELETE_THERE,
            "commands.delete-tag-on-server",
            vec![tag(), remote()],
        ),
        command(RESTORE, "commands.restore-tag", Vec::new()),
        command(RESTORE_THERE, "commands.restore-tag-on-server", Vec::new()),
        command(
            MOVE_CONFIRMED,
            "commands.move-tag-confirmed",
            vec![
                tag(),
                given(COMMIT_ARGUMENT, true),
                given(MESSAGE_ARGUMENT, true),
                given(SEEN, true),
            ],
        ),
        command(
            DELETE_THERE_CONFIRMED,
            "commands.delete-tag-on-server-confirmed",
            vec![tag(), given(REMOTE_ARGUMENT, true)],
        ),
        field(NAME, "tags.name", "tags.name-placeholder", NAMED),
        field(COMMIT, "tags.commit", "tags.commit-placeholder", AT),
        field(MESSAGE, "tags.message", "tags.message-placeholder", MAKE),
        PickList {
            id: REMOTES.into(),
            title_key: "tags.remotes".into(),
            placeholder_key: None,
        }
        .into(),
        Confirmation {
            id: CONFIRM_MOVE.into(),
            title_key: "tags.move-title".into(),
            text_key: "tags.move-question".into(),
            confirm_key: "tags.move-button".into(),
            command: MOVE_CONFIRMED.into(),
        }
        .into(),
        Confirmation {
            id: CONFIRM_THERE.into(),
            title_key: "tags.delete-there-title".into(),
            text_key: "tags.delete-there-question".into(),
            confirm_key: "delete.button".into(),
            command: DELETE_THERE_CONFIRMED.into(),
        }
        .into(),
        notification(
            "git.tag-moved",
            informs,
            "tags.moved",
            vec![restore(RESTORE)],
        ),
        notification(
            "git.tag-deleted",
            informs,
            "tags.deleted",
            vec![restore(RESTORE)],
        ),
        notification(
            "git.tag-deleted-here",
            informs,
            "tags.deleted",
            vec![
                restore(RESTORE),
                action("tags.delete-there", DELETE_THERE_LAST),
            ],
        ),
        command(
            DELETE_THERE_LAST,
            "commands.delete-last-tag-on-server",
            Vec::new(),
        ),
        notification("git.tag-restored", informs, "tags.restored", Vec::new()),
        notification("git.tag-pushed", informs, "tags.pushed", Vec::new()),
        notification("git.tag-is-there", informs, "tags.is-there", Vec::new()),
        notification(
            "git.tag-differs",
            Severity::Error,
            "tags.differs",
            Vec::new(),
        ),
        notification("git.tag-not-there", informs, "tags.not-there", Vec::new()),
        notification(
            "git.tag-deleted-there",
            informs,
            "tags.deleted-there",
            vec![restore(RESTORE_THERE)],
        ),
        notification("git.no-deleted-tag", informs, "tags.nothing", Vec::new()),
        notification(
            "git.tag-changed",
            Severity::Error,
            "tags.changed",
            Vec::new(),
        ),
    ]
}

/// The button of the notification of a tag that was deleted here: the same tag on the server.
pub const DELETE_THERE_LAST: &str = "git.delete-last-tag-on-server";

fn action(title: &str, command: &str) -> NotificationAction {
    NotificationAction {
        title_key: title.into(),
        command: command.into(),
    }
}

/// `v1` of `refs/tags/v1` and of `v1`.
fn short(name: &str) -> String {
    name.strip_prefix(TAG).unwrap_or(name).to_owned()
}

fn about(name: &str, id: &'static str) -> Told {
    Told::new(id).with("tag", name)
}

/// The object that a tag names; `None`: there is no such tag.
fn named(repository: &gix::Repository, name: &str) -> Option<ObjectId> {
    let reference = repository.try_find_reference(format!("{TAG}{name}").as_str());
    let reference = reference.ok().flatten()?;
    Some(reference.try_id()?.detach())
}

/// A commit as a question names it: its short id and its subject.
fn shown(repository: &gix::Repository, id: ObjectId) -> String {
    let short: String = id.to_string().chars().take(8).collect();
    let commit = repository.find_object(id).ok();
    let commit = commit.and_then(|object| object.peel_to_commit().ok());
    let subject = commit.and_then(|commit| {
        let message = commit.message().ok()?;
        Some(message.summary().to_string())
    });
    match subject {
        Some(subject) => format!("{short} {subject}"),
        None => short,
    }
}

impl Git {
    fn tags_deleted(&self) -> MutexGuard<'_, Deleted> {
        self.tags_gone
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    fn workdir(&self) -> Option<PathBuf> {
        self.location().map(|location| location.workdir)
    }

    fn tag_step(&self, step: Step) -> Result<(), ApiError> {
        self.enqueue(Operation::Tag(Box::new(step)))
    }

    pub(crate) fn delete_tag(&self, name: &str) -> Result<(), ApiError> {
        let name = short(name);
        self.tag_step(Step::Delete { name })
    }

    fn ask_for_a_tag(
        &self,
        field: &str,
        typed: String,
        error: Option<Message>,
        given: &[(&str, String)],
    ) -> Result<(), ApiError> {
        let given = given.iter();
        let given = given.map(|(name, value)| Argument::new(*name, value.clone()));
        let dialogs = &self.host.dialogs;
        dialogs.ask_text(field.into(), typed, error, given.collect())
    }

    /// Runs a command of the module; `None` for another one.
    pub(crate) async fn tags_command(
        &self,
        command: &str,
        arguments: &[Argument],
    ) -> Option<Result<(), ApiError>> {
        let given = |name: &str| text(arguments, name).filter(|text| !text.trim().is_empty());
        let typed = || text(arguments, TEXT).unwrap_or_default();
        if !matches!(
            command,
            NEW | NAMED
                | AT
                | MAKE
                | PUSH
                | DELETE_THERE
                | DELETE_THERE_LAST
                | RESTORE
                | RESTORE_THERE
                | MOVE_CONFIRMED
                | DELETE_THERE_CONFIRMED
        ) {
            return None;
        }
        if !self.repository_now().await {
            return Some(self.say("git.no-repository-branches"));
        }
        let tag = given(TAG_ARGUMENT).map(|name| short(&name));
        let name = tag.unwrap_or_default();
        let commit = given(COMMIT_ARGUMENT).unwrap_or_else(|| "HEAD".to_owned());
        Some(match command {
            NEW => {
                let commit = [(COMMIT_ARGUMENT, commit)];
                self.ask_for_a_tag(NAME, String::new(), None, &commit)
            }
            NAMED => self.tag_is_named(&typed(), commit),
            AT => self.tag_is_at(name, typed()).await,
            MAKE => self.make_tag_or_ask(name, commit, typed()).await,
            MOVE_CONFIRMED => {
                let seen = given(SEEN).and_then(|seen| seen.parse().ok());
                let message = given(MESSAGE_ARGUMENT);
                match seen {
                    Some(over) => self.tag_step(Step::Make {
                        name,
                        commit,
                        message,
                        over: Some(over),
                    }),
                    None => Ok(()),
                }
            }
            PUSH | DELETE_THERE => {
                let remote = given(REMOTE_ARGUMENT);
                self.with_a_remote(command, name, remote).await
            }
            DELETE_THERE_CONFIRMED => match given(REMOTE_ARGUMENT) {
                Some(remote) => self.tag_step(Step::DeleteThere { name, remote }),
                None => Ok(()),
            },
            DELETE_THERE_LAST => {
                let last = self.tags_deleted().here.clone();
                match last.filter(|(repository, _)| *repository == self.workdir()) {
                    Some((_, gone)) => self.with_a_remote(DELETE_THERE, gone.name, None).await,
                    None => self.say("git.no-deleted-tag"),
                }
            }
            RESTORE => {
                let last = self.tags_deleted().here.clone();
                match last.filter(|(repository, _)| *repository == self.workdir()) {
                    Some((_, gone)) => self.tag_step(Step::Restore(gone)),
                    None => self.say("git.no-deleted-tag"),
                }
            }
            _ => {
                let last = self.tags_deleted().on_server.clone();
                match last.filter(|(repository, ..)| *repository == self.workdir()) {
                    Some((_, gone, remote)) => self.tag_step(Step::RestoreThere { gone, remote }),
                    None => self.say("git.no-deleted-tag"),
                }
            }
        })
    }

    /// The name was typed: what git would not take is made right and shown again.
    fn tag_is_named(&self, typed: &str, commit: String) -> Result<(), ApiError> {
        let name = typed.trim();
        let is_right = check_name(name, &Branches::default()).is_ok();
        if is_right {
            let name = [(TAG_ARGUMENT, name.to_owned())];
            return self.ask_for_a_tag(COMMIT, commit, None, &name);
        }
        let better = cleaned(name);
        let error = match better.is_empty() {
            true => Message::new("history.tag.empty"),
            false => Message::new("tags.cleaned").with("name", name),
        };
        self.ask_for_a_tag(NAME, better, Some(error), &[(COMMIT_ARGUMENT, commit)])
    }

    /// The commit was typed: any name that git knows.
    async fn tag_is_at(&self, name: String, typed: String) -> Result<(), ApiError> {
        let revision = match typed.trim() {
            "" => "HEAD",
            revision => revision,
        };
        match self.commit_named(revision.to_owned()).await {
            Some(commit) => {
                let given = [(TAG_ARGUMENT, name), (COMMIT_ARGUMENT, commit)];
                self.ask_for_a_tag(MESSAGE, String::new(), None, &given)
            }
            None => {
                let error = Message::new("tags.no-commit").with("revision", revision);
                self.ask_for_a_tag(COMMIT, typed, Some(error), &[(TAG_ARGUMENT, name)])
            }
        }
    }

    /// Makes the tag, or asks when the name is another tag now.
    async fn make_tag_or_ask(
        &self,
        name: String,
        commit: String,
        message: String,
    ) -> Result<(), ApiError> {
        if check_name(&name, &Branches::default()).is_err() {
            return self.tag_is_named(&name, commit);
        }
        let Some(commit) = self.commit_named(commit).await else {
            return self.say("git.no-commit-selected");
        };
        let (looked, to) = (name.clone(), commit.clone());
        let there = self.read_now(move |repository| {
            let Some(was) = named(repository, &looked) else {
                return Ok(None);
            };
            let to = ObjectId::from_hex(to.as_bytes()).map_err(ReadError::of)?;
            Ok(Some((was, shown(repository, was), shown(repository, to))))
        });
        let there = there.await.ok().flatten();
        let Some((was, from, to)) = there else {
            let message = Some(message).filter(|message| !message.trim().is_empty());
            return self.tag_step(Step::Make {
                name,
                commit,
                message,
                over: None,
            });
        };
        let texts = [("tag", name.clone()), ("from", from), ("to", to)];
        let texts = texts.map(|(name, value)| MessageArgument {
            name: name.into(),
            value,
        });
        let arguments = vec![
            Argument::new(TAG_ARGUMENT, name),
            Argument::new(COMMIT_ARGUMENT, commit),
            Argument::new(MESSAGE_ARGUMENT, message),
            Argument::new(SEEN, was.to_string()),
        ];
        let dialogs = &self.host.dialogs;
        dialogs.confirm(CONFIRM_MOVE.into(), texts.into(), arguments)
    }

    /// Pushes a tag or asks about its deletion on a server; with several remotes and none named a list asks which.
    pub(crate) async fn with_a_remote(
        &self,
        command: &str,
        name: String,
        remote: Option<String>,
    ) -> Result<(), ApiError> {
        if name.is_empty() {
            return self.say("git.no-branch-selected");
        }
        let remotes = self.read_branches().await.map(|branches| branches.remotes);
        let remote = match (remote, remotes.unwrap_or_default().as_slice()) {
            (Some(remote), _) => remote,
            (None, []) => return self.say("git.no-remote"),
            (None, [only]) => only.clone(),
            (None, _) => {
                let context = format!("{command} {name}");
                let lists = &self.host.pick_lists;
                return lists.show(REMOTES.into(), Some(context), PickAnchor::Center);
            }
        };
        if command == PUSH {
            return self.tag_step(Step::Push { name, remote });
        }
        let texts = [("tag", &name), ("remote", &remote)].map(|(name, value)| MessageArgument {
            name: name.into(),
            value: value.clone(),
        });
        let arguments = vec![
            Argument::new(TAG_ARGUMENT, name),
            Argument::new(REMOTE_ARGUMENT, remote),
        ];
        let dialogs = &self.host.dialogs;
        dialogs.confirm(CONFIRM_THERE.into(), texts.into(), arguments)
    }

    /// The remotes for the command and the tag of `context`; `None`: another list.
    pub(crate) async fn tag_items(
        &self,
        list: &str,
        context: Option<&str>,
    ) -> Option<Vec<PickItem>> {
        if list != REMOTES {
            return None;
        }
        let (command, name) = context.and_then(|context| context.split_once(' '))?;
        let remotes = self.read_branches().await.map(|branches| branches.remotes);
        let items = remotes
            .unwrap_or_default()
            .into_iter()
            .map(|remote| PickItem {
                label: Label::Data(remote.clone()),
                detail: None,
                icon: None,
                group_key: None,
                pinned: false,
                command: CommandTarget {
                    command: command.into(),
                    arguments: vec![
                        Argument::new(TAG_ARGUMENT, name),
                        Argument::new(REMOTE_ARGUMENT, remote),
                    ],
                },
            });
        Some(items.collect())
    }

    /// Runs a step of the queue.
    pub(crate) async fn tags_operate(&self, operation: &Operation, step: &Step) -> Told {
        let done = match step {
            Step::Make {
                name,
                commit,
                message,
                over,
            } => {
                self.make_tag(operation, name, commit, message.as_deref(), *over)
                    .await
            }
            Step::Delete { name } => self.delete_tag_here(operation, name).await,
            Step::Restore(gone) => self.restore_tag(operation, gone).await,
            Step::Push { name, remote } => self.push_tag(operation, name, remote).await,
            Step::DeleteThere { name, remote } => {
                self.delete_tag_there(operation, name, remote).await
            }
            Step::RestoreThere { gone, remote } => {
                let what = format!("{}:{TAG}{}", gone.was, gone.name);
                let run = ["push", "--porcelain", remote.as_str(), what.as_str()];
                let ran = self.run_words(operation, Access::Network, &run).await;
                ran.map(|_| {
                    let mut deleted = self.tags_deleted();
                    deleted.on_server.take_if(|(_, last, _)| *last == *gone);
                    about(&gone.name, "git.tag-restored")
                })
            }
        };
        done.unwrap_or_else(|failure| self.failed(&failure, operation))
    }

    async fn run_words(
        &self,
        operation: &Operation,
        access: Access,
        words: &[&str],
    ) -> Result<String, Failure> {
        let words = words.iter().map(|word| (*word).to_owned()).collect();
        let output = self.run_git(operation, access, words).await?;
        Ok(String::from_utf8_lossy(&output.stdout).into_owned())
    }

    async fn tag_now(&self, name: &str) -> Result<Option<ObjectId>, Failure> {
        let name = name.to_owned();
        self.read_now(move |repository| Ok(named(repository, &name)))
            .await
    }

    async fn make_tag(
        &self,
        operation: &Operation,
        name: &str,
        commit: &str,
        message: Option<&str>,
        over: Option<ObjectId>,
    ) -> Result<Told, Failure> {
        if over.is_some() && self.tag_now(name).await? != over {
            return Ok(about(name, "git.tag-changed"));
        }
        let mut words = vec!["tag"];
        words.extend(over.map(|_| "--force"));
        match message {
            // A line of it may begin with `#`.
            Some(message) => words.extend(["-a", "--cleanup=whitespace", "-m", message]),
            // With `tag.gpgSign` git would ask for a message, which this tag has not.
            None => words.push("--no-sign"),
        }
        words.extend([name, commit]);
        self.run_words(operation, Access::Write, &words).await?;
        let to: String = commit.chars().take(8).collect();
        let Some(was) = over else {
            return Ok(about(name, "git.tagged").with("commit", to));
        };
        let gone = Gone {
            name: name.to_owned(),
            was,
            is: self.tag_now(name).await?,
        };
        self.remember_the_tag(gone);
        Ok(about(name, "git.tag-moved").with("commit", to))
    }

    /// The buttons are of the last deletion: the notification of an earlier one would bring back this tag.
    fn remember_the_tag(&self, gone: Gone) {
        for earlier in ["git.tag-moved", "git.tag-deleted", "git.tag-deleted-here"] {
            let _ = self.host.notifications.hide(earlier.into());
        }
        let repository = self.workdir();
        self.tags_deleted().here = Some((repository, gone));
    }

    async fn delete_tag_here(&self, operation: &Operation, name: &str) -> Result<Told, Failure> {
        let Some(was) = self.tag_now(name).await? else {
            return Ok(Told::new("git.failed.no-branch").with("branch", name));
        };
        self.run_words(operation, Access::Write, &["tag", "-d", name])
            .await?;
        // The log of a tag that is gone shows every branch.
        self.forget_in_the_log(&format!("{TAG}{name}"), None);
        self.remember_the_tag(Gone {
            name: name.to_owned(),
            was,
            is: None,
        });
        let has_remotes = !self.read_branches().await?.remotes.is_empty();
        Ok(about(
            name,
            match has_remotes {
                true => "git.tag-deleted-here",
                false => "git.tag-deleted",
            },
        ))
    }

    async fn restore_tag(&self, operation: &Operation, gone: &Gone) -> Result<Told, Failure> {
        if self.tag_now(&gone.name).await? != gone.is {
            return Ok(about(&gone.name, "git.tag-changed"));
        }
        let was = gone.was.to_string();
        // Of a tag with a message it is the object of the tag, so the message comes back too.
        let name = format!("{TAG}{}", gone.name);
        let words = ["update-ref", name.as_str(), was.as_str()];
        self.run_words(operation, Access::Write, &words).await?;
        let mut deleted = self.tags_deleted();
        deleted.here.take_if(|(_, last)| *last == *gone);
        Ok(about(&gone.name, "git.tag-restored"))
    }

    async fn push_tag(
        &self,
        operation: &Operation,
        name: &str,
        remote: &str,
    ) -> Result<Told, Failure> {
        let what = format!("{TAG}{name}");
        let words = ["push", "--porcelain", "--progress", remote, what.as_str()];
        let id = match self.run_words(operation, Access::Network, &words).await {
            // `=` before the reference: the server had it.
            Ok(report) if report.lines().any(|line| line.starts_with('=')) => "git.tag-is-there",
            Ok(_) => "git.tag-pushed",
            Err(failure)
                if failure.reason == Reason::RemoteRejected
                    && failure.text.contains("already exists") =>
            {
                "git.tag-differs"
            }
            Err(failure) => return Err(failure),
        };
        Ok(about(name, id).with("remote", remote))
    }

    /// After the push of a branch of the repository `here`: the tags that the setting sends with it. The branch is on the
    /// server already, so what goes wrong with them is told apart from it.
    pub(crate) async fn push_the_tags_too(
        &self,
        operation: &Operation,
        here: &Target,
        order: &Order,
        target: &PushTarget,
    ) {
        let way = match self.host.settings.get(WITH_A_BRANCH.into()) {
            Ok(Value::Text(way)) => way,
            _ => return,
        };
        let remote = target.remote.as_str();
        // The same commits again: of a part of a branch the later ones stay here.
        let what = format!("{}:{}", order.source(), target.branch);
        let words = match way.as_str() {
            "current" => [
                "push",
                "--porcelain",
                "--follow-tags",
                remote,
                what.as_str(),
            ],
            "all" => ["push", "--porcelain", "--progress", "--tags", remote],
            _ => return,
        };
        let run = GitRun::new(Access::Network, words);
        match self.run_git_in(here, operation, run).await {
            Ok(output) => {
                let report = String::from_utf8_lossy(&output.stdout);
                let sent = push_report(&report).into_iter();
                let sent = sent.filter(|(reference, pushed)| {
                    reference.starts_with(TAG) && *pushed == Pushed::Created
                });
                let count = sent.count();
                if count > 0 {
                    let sent = Told::new("git.tags-pushed").with("remote", remote);
                    self.tell(sent.with("count", count.to_string()));
                }
            }
            Err(failure) => {
                let left = Told::new("git.tags-not-pushed").with("remote", remote);
                self.tell(left.with("git", failure.text.trim()));
            }
        }
    }

    async fn delete_tag_there(
        &self,
        operation: &Operation,
        name: &str,
        remote: &str,
    ) -> Result<Told, Failure> {
        let full = format!("{TAG}{name}");
        let look = ["ls-remote", "--refs", remote, full.as_str()];
        let listed = self.run_words(operation, Access::Network, &look).await?;
        let mut there = listed.lines().filter_map(|line| line.split_once('\t'));
        let there = there.find(|(_, reference)| *reference == full);
        let there = there.and_then(|(id, _)| ObjectId::from_hex(id.as_bytes()).ok());
        let Some(was) = there else {
            return Ok(about(name, "git.tag-not-there").with("remote", remote));
        };
        // Restore needs the object, which may be only on the server.
        let is_here = self.read_now(move |repository| Ok(repository.find_object(was).is_ok()));
        if !is_here.await? {
            let fetch = ["fetch", "--no-tags", remote, full.as_str()];
            self.run_words(operation, Access::Network, &fetch).await?;
        }
        let lease = format!("--force-with-lease={full}:{was}");
        let what = format!(":{full}");
        let push = ["push", "--porcelain", lease.as_str(), remote, what.as_str()];
        self.run_words(operation, Access::Network, &push).await?;
        let gone = Gone {
            name: name.to_owned(),
            was,
            is: None,
        };
        self.tags_deleted().on_server = Some((self.workdir(), gone, remote.to_owned()));
        Ok(about(name, "git.tag-deleted-there").with("remote", remote))
    }
}
