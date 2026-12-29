//! The services `pick-lists` and `dialogs` of the host (GIT-4, docs/decisions/0051, 0057, 0073): a plugin shows a
//! list of choices, asks for a line of text or whether to do something that cannot be undone, from any thread;
//! the window of the project shows it in the main thread. Here is what does not need the window: the checks, and the queue of what was asked, which the
//! window takes ([`PickRequests`]). The interface draws by these data (AR-5): `crates/ui/src/pick_lists`.

use std::sync::{Arc, Mutex};

use async_channel::{Receiver, Sender};

use crate::{
    api::{
        commands::Argument,
        dialogs::{Confirmation, Dialogs, TextPrompt},
        errors::ApiError,
        pick_lists::{PickAnchor, PickList, PickLists},
        status_bar::StatusItem,
        texts::{Message, MessageArgument},
    },
    error::ErrorCode,
    id::PluginId,
    lock,
    registry::Registry,
};

/// What a plugin asked the window to show, in the order it asked. Whatever was shown before closes.
#[derive(Clone, Debug, PartialEq)]
pub enum PickRequest {
    /// A list of choices: the core asks `pick-list-handler.items` for its items.
    Show {
        plugin: PluginId,
        list: PickList,
        context: Option<String>,
        /// The status item of the plugin above which the list is shown; `None` in the middle of the window.
        anchor: Option<String>,
    },
    /// A field for one line of text.
    Ask {
        plugin: PluginId,
        prompt: TextPrompt,
        initial: String,
        /// Why the answer before was not taken, as the plugin said it.
        error: Option<Message>,
        arguments: Vec<Argument>,
    },
    /// A question whether to do something (`dialogs.confirm`): the button of the plugin runs its command with
    /// `arguments`, Cancel nothing.
    Confirm {
        plugin: PluginId,
        confirmation: Confirmation,
        /// What replaces `%{name}` in the text.
        texts: Vec<MessageArgument>,
        arguments: Vec<Argument>,
    },
}

impl PickRequest {
    /// The plugin that asked to show it.
    pub fn plugin(&self) -> &PluginId {
        match self {
            Self::Show { plugin, .. } | Self::Ask { plugin, .. } | Self::Confirm { plugin, .. } => {
                plugin
            }
        }
    }

    /// A line for the logs of the tests: `show-list git.branches - status-item git.branch`,
    /// `ask-text git.new-branch "feature" error branches.taken`,
    /// `confirm git.confirm-abort operation=merge -> git.abort-confirmed operation=merge`.
    pub fn described(&self) -> String {
        match self {
            Self::Show {
                list,
                context,
                anchor,
                ..
            } => {
                let context = context.as_deref().unwrap_or("-");
                let anchor = match anchor {
                    Some(item) => format!("status-item {item}"),
                    None => "center".to_owned(),
                };
                format!("show-list {} {context} {anchor}", list.id)
            }
            Self::Ask {
                prompt,
                initial,
                error,
                ..
            } => {
                let mut line = format!("ask-text {} {initial:?}", prompt.id);
                if let Some(error) = error {
                    line.push_str(&format!(" error {}", error.key));
                }
                line
            }
            Self::Confirm {
                confirmation,
                texts,
                arguments,
                ..
            } => {
                let mut line = format!("confirm {}", confirmation.id);
                for text in texts {
                    line.push_str(&format!(" {}={}", text.name, text.value));
                }
                line.push_str(&format!(" -> {}", confirmation.command));
                for argument in arguments {
                    line.push_str(&format!(" {}={}", argument.name, shown(&argument.value)));
                }
                line
            }
        }
    }
}

/// A value of an argument as the logs of the tests write it.
fn shown(value: &crate::api::values::Value) -> String {
    use crate::api::values::Value;
    match value {
        Value::Boolean(value) => value.to_string(),
        Value::Integer(value) => value.to_string(),
        Value::Number(value) => value.to_string(),
        Value::Text(value) => value.clone(),
        Value::Texts(values) => values.join(","),
    }
}

/// The longest text a prompt begins with, in bytes, and how many requests wait for the window (docs/decisions/0216).
const MOST_TO_BEGIN_WITH: usize = 10_000;
const MOST_PENDING: usize = 16;

/// The services: a clone is the same queue. Every method returns at once (AR-4).
#[derive(Clone)]
pub struct PickListService {
    registry: Registry,
    pending: Arc<Mutex<Vec<PickRequest>>>,
    signal: Sender<()>,
}

/// What plugins asked for and the window has not shown yet.
pub struct PickRequests {
    pending: Arc<Mutex<Vec<PickRequest>>>,
    signals: Receiver<()>,
}

/// The services and the queue the window of the project takes.
pub fn pick_lists(registry: Registry) -> (PickListService, PickRequests) {
    // One signal is enough: whoever takes it takes everything that is pending.
    let (signal, signals) = async_channel::bounded(1);
    let pending = Arc::<Mutex<Vec<PickRequest>>>::default();
    let service = PickListService {
        registry,
        pending: pending.clone(),
        signal,
    };
    (service, PickRequests { pending, signals })
}

impl PickRequests {
    /// What is pending; waits until something is. `None` when the services are gone.
    pub async fn next(&self) -> Option<Vec<PickRequest>> {
        loop {
            self.signals.recv().await.ok()?;
            let taken = self.take();
            if !taken.is_empty() {
                return Some(taken);
            }
        }
    }

    /// What is pending now, possibly nothing.
    pub fn take(&self) -> Vec<PickRequest> {
        std::mem::take(&mut *lock(&self.pending))
    }
}

impl PickListService {
    fn request(&self, request: PickRequest) {
        if self.signal.is_closed() {
            return; // together with the window: nobody will show it
        }
        // Whatever was shown before closes, so only the last ones matter: a plugin that asks in a loop keeps no queue.
        let mut pending = lock(&self.pending);
        if pending.len() >= MOST_PENDING {
            pending.remove(0);
        }
        pending.push(request);
        drop(pending);
        // The channel is full when a signal is there already.
        let _ = self.signal.try_send(());
    }

    /// The list and the status item it is shown above, both of one plugin.
    fn check_list(
        &self,
        list: &str,
        anchor: &PickAnchor,
    ) -> Result<(PluginId, PickList, Option<String>), ApiError> {
        let entry = self.registry.find::<PickList>(list).ok_or_else(|| {
            ErrorCode::ContributionUnknown.error(
                format!("pick list {list}"),
                "there is no such pick list",
                "the id of a registered `pick-list`",
                "correct the id or contribute the pick list",
            )
        })?;
        let anchor = match anchor {
            PickAnchor::Center => None,
            PickAnchor::StatusItem(item) => {
                let found = self.registry.find::<StatusItem>(item).ok_or_else(|| {
                    ErrorCode::StatusBarUnknown.error(
                        format!("plugin {}, pick list {list}", entry.plugin),
                        format!("there is no status item {item}"),
                        "the id of a registered status item of the plugin",
                        "correct the id, or show the list in the middle of the window",
                    )
                })?;
                if found.plugin != entry.plugin {
                    return Err(ErrorCode::ContributionForeignId.error(
                        format!("plugin {}, pick list {list}", entry.plugin),
                        format!(
                            "the status item {item} is one of the plugin {}",
                            found.plugin
                        ),
                        "a status item of the plugin of the list",
                        "show the list above a status item of the same plugin",
                    ));
                }
                Some(item.clone())
            }
        };
        Ok((entry.plugin.clone(), entry.value.clone(), anchor))
    }
}

impl PickLists for PickListService {
    fn show(
        &self,
        list: String,
        context: Option<String>,
        anchor: PickAnchor,
    ) -> Result<(), ApiError> {
        let (plugin, list, anchor) = self.check_list(&list, &anchor)?;
        self.request(PickRequest::Show {
            plugin,
            list,
            context,
            anchor,
        });
        Ok(())
    }
}

impl Dialogs for PickListService {
    fn ask_text(
        &self,
        prompt: String,
        initial: String,
        mut error: Option<Message>,
        arguments: Vec<Argument>,
    ) -> Result<(), ApiError> {
        let entry = self.registry.find::<TextPrompt>(&prompt).ok_or_else(|| {
            ErrorCode::ContributionUnknown.error(
                format!("text prompt {prompt}"),
                "there is no such text prompt",
                "the id of a registered `text-prompt`",
                "correct the id or contribute the text prompt",
            )
        })?;
        let place = format!("plugin {}, text prompt {prompt}", entry.plugin);
        if let Some(error) = &mut error {
            self.registry
                .check_message(entry.plugin.as_str(), error, &place)?;
            self.registry
                .bound_arguments(entry.plugin.as_str(), &mut error.arguments);
        }
        if initial.len() > MOST_TO_BEGIN_WITH {
            return Err(ErrorCode::CallTooBig.error(
                place,
                format!("the text to begin with has {} bytes", initial.len()),
                format!("one line of at most {MOST_TO_BEGIN_WITH} bytes"),
                "ask for a name or a line; a longer text is a file, opened with `editor.open-file`",
            ));
        }
        self.request(PickRequest::Ask {
            plugin: entry.plugin.clone(),
            prompt: entry.value.clone(),
            initial,
            error,
            arguments,
        });
        Ok(())
    }

    fn confirm(
        &self,
        confirmation: String,
        mut texts: Vec<MessageArgument>,
        arguments: Vec<Argument>,
    ) -> Result<(), ApiError> {
        let entry = self
            .registry
            .find::<Confirmation>(&confirmation)
            .ok_or_else(|| {
                ErrorCode::ContributionUnknown.error(
                    format!("confirmation {confirmation}"),
                    "there is no such confirmation",
                    "the id of a registered `confirmation`",
                    "correct the id or contribute the confirmation",
                )
            })?;
        self.registry
            .bound_arguments(entry.plugin.as_str(), &mut texts);
        self.request(PickRequest::Confirm {
            plugin: entry.plugin.clone(),
            confirmation: entry.value.clone(),
            texts,
            arguments,
        });
        Ok(())
    }
}

#[cfg(test)]
mod tests;
