//! Create Git Repository, Manage Remotes… and Get the Whole History (G50, GT-169, GT-171, GT-172, GT-72,
//! docs/decisions/0199).
//!
//! - Manage Remotes… shows the remotes in a list of the core; one leads to what can be done with it: another address,
//!   another name, Remove, which is asked about. Add Remote… asks for the name, then for the address. The menu of a
//!   remote in the tree of the branches has the same.
//! - The name and the password in an address are shown nowhere: the field of the address has it without them, and an
//!   answer that changes nothing there keeps the address as it is.
//! - Create Git Repository makes one in the directory of the project; the commits are the business of the window Commit.
//! - A repository with a part of its history (a shallow clone) is told about once, with the button that downloads the rest.
//! - Every write is an operation of the queue ([`crate::operations`]).

use gix::bstr::ByteSlice as _;
use webcyclone_plugin_api::{
    commands::{Argument, Command, Parameter},
    diagnostics::Severity,
    dialogs::{Confirmation, TextPrompt},
    errors::ApiError,
    icons::{ActionIcon, Icon},
    manifest::Contribution,
    notifications::{Notification, NotificationAction},
    pick_lists::{PickAnchor, PickItem, PickList},
    search::CommandTarget,
    storage::Store,
    texts::{Label, Message, MessageArgument},
    values::{Value, ValueKind},
};

use crate::{
    Git, Wanted,
    actions::FETCH,
    branch_actions::Line,
    commit::commands::COMMIT,
    console::{HIDDEN, mask_addresses},
    failure::Failure,
    operations::{Operation, Told},
    repository::Read,
    run::{Access, GitRun, Target},
};

/// Actions of the project.
pub const CREATE_REPOSITORY: &str = "git.create-repository";
pub const UNSHALLOW: &str = "git.unshallow";
pub const MANAGE: &str = "git.manage-remotes";
pub const ADD: &str = "git.remote-add";
/// The actions of a remote, with its row in the tree of the branches or its name.
pub const EDIT: &str = "git.remote-edit";
pub const RENAME: &str = "git.remote-rename";
pub const REMOVE: &str = "git.remote-remove";
/// The commands of the list, the fields and the question.
pub const ACTIONS: &str = "git.remote-actions";
pub const ADD_NAME: &str = "git.remote-add-name";
pub const ADD_ADDRESS: &str = "git.remote-add-address";
pub const SET_ADDRESS: &str = "git.remote-set-address";
pub const RENAME_TO: &str = "git.remote-rename-to";
pub const REMOVE_CONFIRMED: &str = "git.remote-remove-confirmed";
/// The list, the fields and the question.
pub const REMOTES: &str = "git.remotes";
pub const NAME_PROMPT: &str = "git.remote-name";
pub const ADDRESS_PROMPT: &str = "git.remote-address";
pub const EDIT_PROMPT: &str = "git.remote-new-address";
pub const RENAME_PROMPT: &str = "git.remote-new-name";
pub const CONFIRM_REMOVE: &str = "git.remote-confirm-remove";

/// The parameters: the name of a remote, and the row of the tree of the branches.
const REMOTE: &str = "remote";
const ELEMENT: &str = "element";
/// What the id of the row of a remote starts with.
pub(crate) const ROW: &str = "remote:";
/// Where the project remembers that the short history was told about.
const TOLD_SHALLOW: &str = "told-shallow";

/// A step of the queue.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Step {
    CreateRepository,
    /// The rest of the history of a shallow clone.
    Unshallow,
    Add {
        name: String,
        address: String,
    },
    SetAddress {
        name: String,
        address: String,
    },
    Rename {
        name: String,
        to: String,
    },
    Remove {
        name: String,
    },
}

impl Step {
    /// What the status item says while it runs.
    pub(crate) fn message(&self) -> Message {
        let with = |key: &str, name: &str| Message::new(key).with("remote", name);
        match self {
            Self::CreateRepository => Message::new("progress.create-repository"),
            Self::Unshallow => Message::new("progress.unshallow"),
            Self::Add { name, .. } => with("progress.remote-add", name),
            Self::SetAddress { name, .. } | Self::Rename { name, .. } => {
                with("progress.remote-change", name)
            }
            Self::Remove { name } => with("progress.remote-remove", name),
        }
    }
}

/// A remote as the configuration has it, before `url.<base>.insteadOf` changes the address.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Remote {
    pub name: String,
    /// The first address of fetch; empty without one.
    pub address: String,
    /// Where a push goes when it goes elsewhere.
    pub push: Option<String>,
}

impl Remote {
    fn shown(&self) -> String {
        shown(&self.address)
    }

    /// What the list says beside the name.
    fn detail(&self) -> String {
        match &self.push {
            Some(push) => format!("{}, push: {}", self.shown(), shown(push)),
            None => self.shown(),
        }
    }
}

/// An address without the password or the token in it. The name in one of SSH, `ssh://git@host/…`, is not a secret.
fn shown(address: &str) -> String {
    let name = address.strip_prefix("ssh://");
    let name = name.and_then(|rest| rest.split_once('@'));
    match name {
        Some((name, _)) if !name.contains([':', '/']) => address.to_owned(),
        _ => mask_addresses(address),
    }
}

/// What the person typed over [`shown`]: the password that was hidden comes back for the same host, and goes nowhere
/// else.
fn with_the_password(typed: &str, before: &str) -> String {
    let parts = |address: &str| {
        let (protocol, rest) = address.split_once("://")?;
        let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
        let (host, path) = rest.split_at(end);
        let (secret, host) = host.rsplit_once('@')?;
        Some([protocol, secret, host, path].map(str::to_owned))
    };
    let Some([protocol, secret, host, path]) = parts(typed) else {
        return typed.to_owned();
    };
    if secret != HIDDEN {
        return typed.to_owned();
    }
    match parts(before) {
        Some([old_protocol, secret, old_host, _])
            if (&old_protocol, &old_host) == (&protocol, &host) =>
        {
            format!("{protocol}://{secret}@{host}{path}")
        }
        _ => format!("{protocol}://{host}{path}"),
    }
}

/// The remotes by their names.
pub(crate) fn read(repository: &gix::Repository) -> Read<Vec<Remote>> {
    let config = repository.config_snapshot();
    let value = |name: &str, key: &str| {
        let found = config.string(format!("remote.{name}.{key}").as_str())?;
        Some(found.to_string())
    };
    let names = repository.remote_names().into_iter();
    let names = names.filter_map(|name| Some(name.to_str().ok()?.to_owned()));
    let remotes = names.map(|name| Remote {
        address: value(&name, "url").unwrap_or_default(),
        push: value(&name, "pushUrl"),
        name,
    });
    Ok(remotes.collect())
}

/// The key of what is wrong with the name of a remote; `others` are the names that are taken.
fn wrong_name(name: &str, others: &[&str]) -> Option<&'static str> {
    if name.is_empty() {
        return Some("remotes.errors.no-name");
    }
    let reference = format!("refs/remotes/{name}/main");
    let is_valid = gix::validate::reference::name(reference.as_str().into()).is_ok();
    if !is_valid || name.starts_with('-') || name.contains(char::is_whitespace) {
        return Some("remotes.errors.invalid-name");
    }
    others.contains(&name).then_some("remotes.errors.taken")
}

/// The same of an address: git takes nearly everything, also the path of a directory.
fn wrong_address(address: &str) -> Option<&'static str> {
    if address.is_empty() {
        return Some("remotes.errors.no-address");
    }
    let is_option = address.starts_with('-');
    (is_option || address.contains(char::is_control)).then_some("remotes.errors.invalid-address")
}

/// The menu of a remote in the tree of the branches, and the one of the group Remote.
pub(crate) fn menu(is_a_remote: bool) -> Vec<Line> {
    let item = |command: &'static str, key: &str| Line::Item {
        command,
        message: Message::new(key),
        available: true,
    };
    let all = [
        item(ADD, "remotes.add"),
        item(MANAGE, "commands.manage-remotes"),
    ];
    let own = [
        item(EDIT, "remotes.edit"),
        item(RENAME, "remotes.rename"),
        item(REMOVE, "remotes.remove"),
        Line::Separator,
    ];
    let own = own.into_iter().filter(|_| is_a_remote);
    own.chain(all).collect()
}

/// The contributions, a block of their own in the manifest.
pub(crate) fn contributions() -> Vec<Contribution> {
    let command = |id: &str, title: &str, parameters: &[(&str, bool)]| -> Contribution {
        let parameters = parameters.iter().map(|(name, required)| Parameter {
            name: (*name).into(),
            kind: ValueKind::Text,
            required: *required,
        });
        Command {
            id: id.into(),
            title_key: title.into(),
            condition: None,
            parameters: parameters.collect(),
        }
        .into()
    };
    let prompt = |id: &str, title: &str, placeholder: &str, command: &str| -> Contribution {
        TextPrompt {
            id: id.into(),
            title_key: title.into(),
            placeholder_key: Some(placeholder.into()),
            command: command.into(),
        }
        .into()
    };
    let of_a_row = [(ELEMENT, false), (REMOTE, false)];
    let answer = [("text", true), (REMOTE, true)];
    let mut contributions = vec![
        command(CREATE_REPOSITORY, "commands.create-repository", &[]),
        command(UNSHALLOW, "commands.unshallow", &[]),
        command(MANAGE, "commands.manage-remotes", &[]),
        command(ADD, "commands.remote-add", &[]),
        command(ACTIONS, "commands.remote-actions", &[(REMOTE, true)]),
        command(EDIT, "commands.remote-edit", &of_a_row),
        command(RENAME, "commands.remote-rename", &of_a_row),
        command(REMOVE, "commands.remote-remove", &of_a_row),
        command(ADD_NAME, "commands.remote-add-name", &[("text", true)]),
        command(ADD_ADDRESS, "commands.remote-add-address", &answer),
        command(SET_ADDRESS, "commands.remote-set-address", &answer),
        command(RENAME_TO, "commands.remote-rename-to", &answer),
        command(
            REMOVE_CONFIRMED,
            "commands.remote-remove-confirmed",
            &[(REMOTE, true)],
        ),
        PickList {
            id: REMOTES.into(),
            title_key: "remotes.title".into(),
            placeholder_key: Some("remotes.filter".into()),
        }
        .into(),
        prompt(NAME_PROMPT, "remotes.name-title", "remotes.name", ADD_NAME),
        prompt(
            ADDRESS_PROMPT,
            "remotes.address-title",
            "remotes.address",
            ADD_ADDRESS,
        ),
        prompt(
            EDIT_PROMPT,
            "remotes.edit-title",
            "remotes.address",
            SET_ADDRESS,
        ),
        prompt(
            RENAME_PROMPT,
            "remotes.rename-title",
            "remotes.name",
            RENAME_TO,
        ),
        Confirmation {
            id: CONFIRM_REMOVE.into(),
            title_key: "remotes.remove-title".into(),
            text_key: "remotes.remove-question".into(),
            confirm_key: "remotes.remove-button".into(),
            command: REMOVE_CONFIRMED.into(),
        }
        .into(),
    ];
    let notifications = NOTIFICATIONS.map(|(id, text_key, severity, button)| -> Contribution {
        let button = button.map(|(title_key, command)| NotificationAction {
            title_key: title_key.into(),
            command: command.into(),
        });
        Notification {
            id: id.into(),
            severity,
            text_key: text_key.into(),
            actions: button.into_iter().collect(),
        }
        .into()
    });
    contributions.extend(notifications);
    contributions
}

/// The id, the text, the kind, and the key and the command of the button.
type Notice = (
    &'static str,
    &'static str,
    Severity,
    Option<(&'static str, &'static str)>,
);

const NOTIFICATIONS: [Notice; 12] = [
    (
        "git.repository-created",
        "remotes.created",
        Severity::Information,
        // The window Commit has every file of the project under Unversioned Files.
        Some(("remotes.created-commit", COMMIT)),
    ),
    (
        "git.already-a-repository",
        "remotes.already",
        Severity::Information,
        None,
    ),
    (
        "git.no-repository-remotes",
        "remotes.no-repository",
        Severity::Warning,
        Some(("commands.create-repository", CREATE_REPOSITORY)),
    ),
    (
        "git.no-remote-chosen",
        "remotes.none-chosen",
        Severity::Information,
        Some(("commands.manage-remotes", MANAGE)),
    ),
    (
        "git.remote-gone",
        "remotes.gone",
        Severity::Warning,
        Some(("commands.manage-remotes", MANAGE)),
    ),
    (
        "git.remote-added",
        "remotes.added",
        Severity::Information,
        Some(("commands.fetch", FETCH)),
    ),
    (
        "git.remote-changed",
        "remotes.changed",
        Severity::Information,
        Some(("commands.fetch", FETCH)),
    ),
    (
        "git.remote-renamed",
        "remotes.renamed",
        Severity::Information,
        None,
    ),
    (
        "git.remote-removed",
        "remotes.removed",
        Severity::Information,
        None,
    ),
    (
        "git.shallow",
        "remotes.shallow",
        Severity::Information,
        Some(("commands.unshallow", UNSHALLOW)),
    ),
    (
        "git.unshallowed",
        "remotes.unshallowed",
        Severity::Information,
        None,
    ),
    (
        "git.not-shallow",
        "remotes.not-shallow",
        Severity::Information,
        None,
    ),
];

fn text(arguments: &[Argument], name: &str) -> Option<String> {
    let argument = arguments.iter().find(|argument| argument.name == name)?;
    match &argument.value {
        Value::Text(text) => Some(text.clone()),
        _ => None,
    }
}

impl Git {
    /// Runs a command of the remotes; `None` when it is not one.
    pub(crate) async fn remotes_command(
        &self,
        command: &str,
        arguments: &[Argument],
    ) -> Option<Result<(), ApiError>> {
        let typed = text(arguments, "text").unwrap_or_default();
        let typed = typed.trim();
        match command {
            CREATE_REPOSITORY => return Some(self.create_repository().await),
            UNSHALLOW | MANAGE | ADD | ACTIONS | EDIT | RENAME | REMOVE | ADD_NAME
            | ADD_ADDRESS | SET_ADDRESS | RENAME_TO | REMOVE_CONFIRMED => {}
            _ => return None,
        }
        if !self.repository_now().await {
            return Some(self.say("git.no-repository-remotes"));
        }
        if !self.host.project.is_trusted() {
            let step = Operation::Remote(Step::Unshallow);
            self.tell(self.failed(&Failure::untrusted(), &step));
            return Some(Ok(()));
        }
        if command == UNSHALLOW {
            return Some(self.enqueue(Operation::Remote(Step::Unshallow)));
        }
        let remotes = match self.read_now(read).await {
            Ok(remotes) => remotes,
            Err(failure) => {
                self.tell(self.failed(&failure, &Operation::Fetch));
                return Some(Ok(()));
            }
        };
        let names: Vec<&str> = remotes.iter().map(|remote| remote.name.as_str()).collect();
        match command {
            MANAGE => return Some(self.show_remotes(None)),
            ADD => {
                // The first one is `origin`, as a clone names it.
                let initial = if names.is_empty() { "origin" } else { "" };
                return Some(self.ask_remote(NAME_PROMPT, initial, None, None));
            }
            ADD_NAME => {
                return Some(match wrong_name(typed, &names) {
                    Some(why) => {
                        let why = Message::new(why).with("name", typed);
                        self.ask_remote(NAME_PROMPT, typed, Some(why), None)
                    }
                    None => self.ask_remote(ADDRESS_PROMPT, "", None, Some(typed)),
                });
            }
            ADD_ADDRESS => {
                let name = text(arguments, REMOTE).unwrap_or_default();
                if let Some(why) = wrong_name(&name, &names) {
                    // It came meanwhile, such as from a terminal.
                    let why = Message::new(why).with("name", name.as_str());
                    return Some(self.ask_remote(NAME_PROMPT, &name, Some(why), None));
                }
                return Some(match wrong_address(typed) {
                    Some(why) => {
                        let why = Some(Message::new(why));
                        self.ask_remote(ADDRESS_PROMPT, typed, why, Some(&name))
                    }
                    None => self.enqueue(Operation::Remote(Step::Add {
                        name,
                        address: typed.to_owned(),
                    })),
                });
            }
            _ => {}
        }
        let of_the_row = text(arguments, ELEMENT);
        let of_the_row = of_the_row.and_then(|row| Some(row.strip_prefix(ROW)?.to_owned()));
        let Some(name) = text(arguments, REMOTE).or(of_the_row) else {
            return Some(self.say("git.no-remote-chosen"));
        };
        let Some(remote) = remotes.iter().find(|remote| remote.name == name) else {
            self.tell(Told::new("git.remote-gone").with("remote", name));
            return Some(Ok(()));
        };
        let others = || -> Vec<&str> {
            let others = names.iter().filter(|other| **other != name);
            others.copied().collect()
        };
        Some(match command {
            ACTIONS => self.show_remotes(Some(name)),
            EDIT => self.ask_remote(EDIT_PROMPT, &remote.shown(), None, Some(&name)),
            RENAME => self.ask_remote(RENAME_PROMPT, &name, None, Some(&name)),
            REMOVE => {
                let texts = [("remote", name.clone()), ("address", remote.shown())];
                let texts = texts.map(|(name, value)| MessageArgument {
                    name: name.into(),
                    value,
                });
                let arguments = vec![Argument::new(REMOTE, name)];
                let dialogs = &self.host.dialogs;
                dialogs.confirm(CONFIRM_REMOVE.into(), texts.into(), arguments)
            }
            REMOVE_CONFIRMED => self.enqueue(Operation::Remote(Step::Remove { name })),
            // Nothing is changed: the address with its password stays.
            SET_ADDRESS if typed == remote.shown() => Ok(()),
            SET_ADDRESS => match wrong_address(typed) {
                Some(why) => {
                    let why = Some(Message::new(why));
                    self.ask_remote(EDIT_PROMPT, typed, why, Some(&name))
                }
                None => self.enqueue(Operation::Remote(Step::SetAddress {
                    name,
                    address: with_the_password(typed, &remote.address),
                })),
            },
            RENAME_TO if typed == name => Ok(()),
            RENAME_TO => match wrong_name(typed, &others()) {
                Some(why) => {
                    let why = Message::new(why).with("name", typed);
                    self.ask_remote(RENAME_PROMPT, typed, Some(why), Some(&name))
                }
                None => self.enqueue(Operation::Remote(Step::Rename {
                    name,
                    to: typed.to_owned(),
                })),
            },
            _ => return None,
        })
    }

    fn show_remotes(&self, remote: Option<String>) -> Result<(), ApiError> {
        let lists = &self.host.pick_lists;
        lists.show(REMOTES.into(), remote, PickAnchor::Center)
    }

    fn ask_remote(
        &self,
        prompt: &str,
        initial: &str,
        error: Option<Message>,
        remote: Option<&str>,
    ) -> Result<(), ApiError> {
        let arguments = remote.map(|remote| Argument::new(REMOTE, remote));
        let dialogs = &self.host.dialogs;
        dialogs.ask_text(
            prompt.into(),
            initial.into(),
            error,
            arguments.into_iter().collect(),
        )
    }

    /// The items of the list of the remotes, or of one of them; `None` when it is not this list.
    pub(crate) async fn remotes_items(
        &self,
        list: &str,
        remote: Option<String>,
    ) -> Option<Result<Vec<PickItem>, ApiError>> {
        if list != REMOTES {
            return None;
        }
        let item = |label: Label, command: &str, remote: Option<&str>| PickItem {
            label,
            detail: None,
            icon: None,
            group_key: None,
            pinned: false,
            command: CommandTarget {
                command: command.into(),
                arguments: remote
                    .map(|remote| Argument::new(REMOTE, remote))
                    .into_iter()
                    .collect(),
            },
        };
        let action = |key: &str, command: &str| {
            item(
                Label::Message(Message::new(key)),
                command,
                remote.as_deref(),
            )
        };
        if remote.is_some() {
            return Some(Ok(vec![
                action("remotes.edit", EDIT),
                action("remotes.rename", RENAME),
                action("remotes.remove", REMOVE),
            ]));
        }
        let remotes = self.read_now(read).await.unwrap_or_default();
        let add = PickItem {
            icon: Some(Icon::Action(ActionIcon::Add)),
            pinned: true,
            ..action("remotes.add", ADD)
        };
        let rows = remotes.iter().map(|remote| PickItem {
            detail: Some(remote.detail()),
            ..item(
                Label::Data(remote.name.clone()),
                ACTIONS,
                Some(&remote.name),
            )
        });
        Some(Ok([add].into_iter().chain(rows).collect()))
    }

    /// Create Git Repository: in the directory of the project, when it is in none yet.
    async fn create_repository(&self) -> Result<(), ApiError> {
        if self.repository_now().await {
            let place = self.location().map(|location| location.workdir);
            let place = place.unwrap_or_default().display().to_string();
            self.tell(Told::new("git.already-a-repository").with("directory", place));
            return Ok(());
        }
        self.enqueue(Operation::Remote(Step::CreateRepository))
    }

    /// Runs a step; what to tell of it.
    pub(crate) async fn remote_operate(&self, operation: &Operation, step: &Step) -> Option<Told> {
        let run = |arguments: &[&str]| {
            let arguments: Vec<String> = arguments.iter().map(ToString::to_string).collect();
            self.run_git(operation, Access::Write, arguments)
        };
        let (ran, told) = match step {
            Step::CreateRepository => return self.initialize(operation).await,
            Step::Unshallow => return self.unshallow(operation).await,
            Step::Add { name, address } => (
                run(&["remote", "add", name, address]).await,
                Told::new("git.remote-added").with("remote", name.as_str()),
            ),
            Step::SetAddress { name, address } => (
                run(&["remote", "set-url", name, address]).await,
                Told::new("git.remote-changed")
                    .with("remote", name.as_str())
                    .with("address", shown(address)),
            ),
            Step::Rename { name, to } => (
                run(&["remote", "rename", name, to]).await,
                Told::new("git.remote-renamed")
                    .with("remote", name.as_str())
                    .with("name", to.as_str()),
            ),
            Step::Remove { name } => (
                run(&["remote", "remove", name]).await,
                Told::new("git.remote-removed").with("remote", name.as_str()),
            ),
        };
        Some(match ran {
            Ok(_) => told,
            Err(failure) => self.failed(&failure, operation),
        })
    }

    async fn initialize(&self, operation: &Operation) -> Option<Told> {
        let root = std::path::PathBuf::from(self.host.project.root().await);
        let target = Target {
            repository: root.join(".git"),
            directory: root.clone(),
            filters: Vec::new(),
            differs: Vec::new(),
            unnamed_programs: false,
        };
        let run = GitRun::new(Access::Write, ["init"]);
        let ran = self
            .queue
            .run_with_progress(&target, run, &mut |_| {})
            .await;
        Some(match ran {
            Ok(_) => {
                let _ = self.want(Wanted::DISCOVER);
                let place = root.display().to_string();
                Told::new("git.repository-created").with("directory", place)
            }
            Err(failure) => self.failed(&failure, operation),
        })
    }

    async fn unshallow(&self, operation: &Operation) -> Option<Told> {
        let is_shallow = |repository: &gix::Repository| {
            repository
                .is_shallow()
                .map_err(crate::repository::ReadError::of)
        };
        match self.read_now(is_shallow).await {
            Ok(true) => {}
            Ok(false) => return Some(Told::new("git.not-shallow")),
            Err(failure) => return Some(self.failed(&failure, operation)),
        }
        let arguments = ["fetch", "--unshallow", "--progress"].map(str::to_owned);
        let ran = self.run_git(operation, Access::Network, arguments.into());
        Some(match ran.await {
            Ok(_) => Told::new("git.unshallowed"),
            Err(failure) => self.failed(&failure, operation),
        })
    }

    /// A repository without the beginning of its history is told about once in a project: the log and Annotate end where
    /// it ends.
    pub(crate) fn tell_of_a_short_history(&self, repository: &gix::ThreadSafeRepository) {
        let storage = &self.host.storage;
        let is_told = matches!(
            storage.get(Store::Project, TOLD_SHALLOW.into()),
            Ok(Some(_))
        );
        let is_shallow = repository.to_thread_local().is_shallow();
        if is_told || !is_shallow.unwrap_or_default() {
            return;
        }
        let _ = storage.set(Store::Project, TOLD_SHALLOW.into(), Some("yes".into()));
        self.tell(Told::new("git.shallow"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// G50, GT-169: a name that git would not take, one that is taken, an empty one; the address may be a path with
    /// spaces, and is not an option of git.
    #[test]
    fn g50_gt169_the_name_and_the_address() {
        let others = ["origin", "a/b"];
        assert_eq!(wrong_name("fork", &others), None);
        assert_eq!(wrong_name("team/fork", &others), None);
        assert_eq!(wrong_name("", &others), Some("remotes.errors.no-name"));
        assert_eq!(wrong_name("origin", &others), Some("remotes.errors.taken"));
        for name in ["-x", "a b", "a..b", "a~", "/a", "a.lock"] {
            assert_eq!(
                wrong_name(name, &others),
                Some("remotes.errors.invalid-name"),
                "{name}"
            );
        }
        for address in ["git@host:a/b.git", "https://host/a", "../a b", "/a b/c"] {
            assert_eq!(wrong_address(address), None, "{address}");
        }
        assert_eq!(wrong_address(""), Some("remotes.errors.no-address"));
        for address in ["--upload-pack=touch x", "a\nb"] {
            let wrong = Some("remotes.errors.invalid-address");
            assert_eq!(wrong_address(address), wrong, "{address:?}");
        }
    }

    /// GT-169: a password in an address is not shown; an edit of the path keeps it, another host does not get it.
    #[test]
    fn g50_gt169_the_password_of_an_address() {
        let secret = "https://me:token@git.host/a/b.git";
        assert_eq!(shown(secret), "https://***@git.host/a/b.git");
        for open in [
            "ssh://git@git.host:22/a/b.git",
            "git@git.host:a/b.git",
            "https://git.host/a/b.git",
            "/a/b@c",
        ] {
            assert_eq!(shown(open), open);
        }
        assert_eq!(shown("ssh://me:pw@host/a"), "ssh://***@host/a");
        let after = |typed: &str| with_the_password(typed, secret);
        assert_eq!(
            after("https://***@git.host/a/c.git"),
            "https://me:token@git.host/a/c.git"
        );
        assert_eq!(after("https://***@evil.host/a"), "https://evil.host/a");
        assert_eq!(after("http://***@git.host/a"), "http://git.host/a");
        for typed in ["https://you:pw@git.host/a", "git@git.host:a/b.git", "../a"] {
            assert_eq!(after(typed), typed);
        }
    }

    /// GT-72: the menu of a remote has what is done with it and what the group Remote has.
    #[test]
    fn g50_gt72_the_menu_of_a_remote() {
        let commands = |is_a_remote| {
            let lines = menu(is_a_remote).into_iter();
            let commands = lines.filter_map(|line| match line {
                Line::Item { command, .. } => Some(command),
                Line::Separator => None,
            });
            commands.collect::<Vec<_>>()
        };
        assert_eq!(commands(true), [EDIT, RENAME, REMOVE, ADD, MANAGE]);
        assert_eq!(commands(false), [ADD, MANAGE]);
    }
}
