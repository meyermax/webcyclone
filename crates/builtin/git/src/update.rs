//! How Update Project brings the commits of the server into the current branch (G56, GT-204, docs/decisions/0199): as the
//! branch is configured, by a merge, by a rebase, or as the person says each time — the setting `git.update-method`.

use webcyclone_plugin_api::{
    commands::{Argument, Command, Parameter},
    errors::ApiError,
    manifest::Contribution,
    pick_lists::{PickAnchor, PickItem, PickList},
    search::CommandTarget,
    settings::{Setting, SettingChoice},
    texts::{Label, Message},
    values::{Value, ValueKind},
};

use crate::{Git, operations::Operation, push::rejected::How};

/// `configured`, `merge`, `rebase` or `ask`.
pub const METHOD: &str = "git.update-method";
/// The answer to the question.
pub const UPDATE_BY: &str = "git.update-by";
pub const METHODS: &str = "git.update-methods";
const HOW: &str = "how";

const CONFIGURED: &str = "configured";

/// The ways, with the keys of their texts.
const WAYS: [(&str, &str); 3] = [
    (CONFIGURED, "choices.update-method.configured"),
    ("merge", "choices.update-method.merge"),
    ("rebase", "choices.update-method.rebase"),
];

fn way(name: &str) -> Option<How> {
    match name {
        "merge" => Some(How::Merge),
        "rebase" => Some(How::Rebase),
        _ => None,
    }
}

pub(crate) fn contributions() -> Vec<Contribution> {
    let choice = |(value, title): (&str, &str)| SettingChoice {
        value: Value::Text(value.into()),
        title_key: title.into(),
    };
    let ask = [("ask", "choices.update-method.ask")];
    vec![
        Command {
            id: UPDATE_BY.into(),
            title_key: "commands.update-by".into(),
            condition: None,
            parameters: vec![Parameter {
                name: HOW.into(),
                kind: ValueKind::Text,
                required: true,
            }],
        }
        .into(),
        PickList {
            id: METHODS.into(),
            title_key: "update.title".into(),
            placeholder_key: None,
        }
        .into(),
        Setting {
            key: METHOD.into(),
            kind: ValueKind::Text,
            default: Value::Text(CONFIGURED.into()),
            description_key: "settings.update-method".into(),
            choices: WAYS.into_iter().chain(ask).map(choice).collect(),
            program: false,
        }
        .into(),
    ]
}

impl Git {
    /// Update Project of the current branch, as the setting says, or after the question.
    pub(crate) fn update_project(&self) -> Result<(), ApiError> {
        let method = match self.host.settings.get(METHOD.into()) {
            Ok(Value::Text(method)) => method,
            _ => CONFIGURED.to_owned(),
        };
        match method.as_str() {
            "ask" => self
                .host
                .pick_lists
                .show(METHODS.into(), None, PickAnchor::Center),
            method => self.enqueue(Operation::Pull(way(method))),
        }
    }

    /// `None` for another command.
    pub(crate) fn update_command(
        &self,
        command: &str,
        arguments: &[Argument],
    ) -> Option<Result<(), ApiError>> {
        if command != UPDATE_BY {
            return None;
        }
        let how = arguments.iter().find_map(|argument| match &argument.value {
            Value::Text(how) if argument.name == HOW => Some(how.as_str()),
            _ => None,
        });
        Some(self.enqueue(Operation::Pull(how.and_then(way))))
    }

    /// `None` for another list.
    pub(crate) fn update_items(&self, list: &str) -> Option<Vec<PickItem>> {
        let items = WAYS.iter().map(|(way, title)| PickItem {
            label: Label::Message(Message::new(*title)),
            detail: None,
            icon: None,
            group_key: None,
            pinned: false,
            command: CommandTarget {
                command: UPDATE_BY.into(),
                arguments: vec![Argument::new(HOW, *way)],
            },
        });
        (list == METHODS).then(|| items.collect())
    }
}
