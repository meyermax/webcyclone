//! The commands of the host for third-party plugins (PL-21, docs/decisions/0079): Freeze Plugin and Unfreeze Plugin
//! in Find Action, a built-in plugin of the host, `plugins`, in the registry of each project. Without an argument a
//! command shows the plugins it may act on; with `plugin` — the id, as the window Plugins calls it — it acts on that
//! one. Unfreeze asks first, with a confirmation of the core: the frozen version is gone after it, also when the
//! sources have an error now.

use std::sync::{Arc, Mutex, Weak};

use webcyclone_core::{
    Registry, TrustLevel,
    api::{
        self as api, BoxFuture, Handlers, Plugin, VERSION,
        command_handler::CommandHandler,
        commands::{Argument, Command, Parameter},
        diagnostics::Severity,
        dialogs::Confirmation,
        errors::ApiError,
        manifest::{Contribution, Manifest, StringResource},
        notifications::Notification,
        pick_list_handler::PickListHandler,
        pick_lists::{PickAnchor, PickItem, PickList},
        search::CommandTarget,
        texts::{Label, MessageArgument},
        values::{Value, ValueKind},
    },
};

use super::{PluginState, PluginStatus, project::Project};
use crate::lock;

/// The id of the built-in plugin of the host with the commands for third-party plugins (a name `RESERVED` keeps
/// for the window Plugins).
pub const PLUGINS_PLUGIN: &str = "plugins";
/// Freeze Plugin; the argument `plugin` is the id.
pub const FREEZE: &str = "plugins.freeze";
/// Unfreeze Plugin; the argument `plugin` is the id. Asks first.
pub const UNFREEZE: &str = "plugins.unfreeze";
/// The answer of the question of Unfreeze Plugin; the argument `plugin` is required.
pub const UNFREEZE_CONFIRMED: &str = "plugins.unfreeze-confirmed";

const TO_FREEZE: &str = "plugins.to-freeze";
const TO_UNFREEZE: &str = "plugins.to-unfreeze";
const CONFIRM_UNFREEZE: &str = "plugins.confirm-unfreeze";
const NOTHING_TO_FREEZE: &str = "plugins.nothing-to-freeze";
const NOTHING_TO_UNFREEZE: &str = "plugins.nothing-to-unfreeze";
const FROZEN: &str = "plugins.frozen";
const UNFROZEN: &str = "plugins.unfrozen";
/// The argument of the commands.
const PLUGIN: &str = "plugin";
/// The language of the names of plugins in the lists and the questions: the first release is in English.
const LOCALE: &str = "en";

/// Its texts (QA-4).
const STRINGS: &str = include_str!("../../strings/plugins/en.toml");

/// The plugin in the registry of a project; it goes with the project.
pub(crate) struct Commands {
    registry: Registry,
    registered: Mutex<bool>,
}

impl Commands {
    pub(crate) fn register(
        registry: &Registry,
        services: &api::Host,
        project: Weak<Project>,
    ) -> Result<Arc<Self>, ApiError> {
        let handler = Arc::new(Handler {
            project,
            services: services.clone(),
            registry: registry.clone(),
        });
        let plugin = Plugin {
            manifest: manifest(),
            handlers: Handlers {
                command_handler: Some(handler.clone()),
                pick_list_handler: Some(handler),
                ..Handlers::default()
            },
        };
        registry.register(plugin, TrustLevel::BuiltIn)?;
        Ok(Arc::new(Self {
            registry: registry.clone(),
            registered: Mutex::new(true),
        }))
    }

    pub(crate) fn close(&self) {
        if std::mem::take(&mut *lock(&self.registered)) {
            let _ = self.registry.unregister(PLUGINS_PLUGIN);
        }
    }
}

fn manifest() -> Manifest {
    let command = |id: &str, title: &str, required: bool| -> Contribution {
        Command {
            id: id.into(),
            title_key: title.into(),
            condition: None,
            parameters: vec![Parameter {
                name: PLUGIN.into(),
                kind: ValueKind::Text,
                required,
            }],
        }
        .into()
    };
    let list = |id: &str, title: &str, placeholder: &str| -> Contribution {
        PickList {
            id: id.into(),
            title_key: title.into(),
            placeholder_key: Some(placeholder.into()),
        }
        .into()
    };
    let note = |id: &str, text: &str, severity: Severity| -> Contribution {
        Notification {
            id: id.into(),
            severity,
            text_key: text.into(),
            actions: Vec::new(),
        }
        .into()
    };
    Manifest {
        id: PLUGINS_PLUGIN.into(),
        name_key: "name".into(),
        version: VERSION.into(),
        api_version: VERSION.into(),
        contributions: vec![
            command(FREEZE, "freeze", false),
            command(UNFREEZE, "unfreeze", false),
            command(UNFREEZE_CONFIRMED, "unfreeze-confirmed", true),
            list(TO_FREEZE, "to-freeze", "to-freeze-placeholder"),
            list(TO_UNFREEZE, "to-unfreeze", "to-unfreeze-placeholder"),
            Confirmation {
                id: CONFIRM_UNFREEZE.into(),
                title_key: "unfreeze-title".into(),
                text_key: "unfreeze-question".into(),
                confirm_key: "unfreeze-button".into(),
                command: UNFREEZE_CONFIRMED.into(),
            }
            .into(),
            note(
                NOTHING_TO_FREEZE,
                "nothing-to-freeze",
                Severity::Information,
            ),
            note(
                NOTHING_TO_UNFREEZE,
                "nothing-to-unfreeze",
                Severity::Information,
            ),
            note(FROZEN, "frozen", Severity::Information),
            note(UNFROZEN, "unfrozen", Severity::Information),
        ],
        strings: vec![StringResource {
            locale: "en".into(),
            toml: STRINGS.into(),
        }],
        implementation: None,
        main: None,
        activation: Vec::new(),
        permissions: None,
    }
}

struct Handler {
    project: Weak<Project>,
    services: api::Host,
    registry: Registry,
}

/// A plugin that Freeze Plugin may freeze: registered, from its sources.
fn may_freeze(status: &PluginStatus) -> bool {
    !status.frozen && matches!(status.state, PluginState::Registered | PluginState::Running)
}

impl Handler {
    fn project(&self) -> Result<Arc<Project>, ApiError> {
        self.project.upgrade().ok_or_else(|| {
            ApiError::new(
                "call.cancelled",
                PLUGINS_PLUGIN,
                "the project is closed",
                "an open project",
                "open the project again",
            )
        })
    }

    /// The name of a plugin as the person knows it; its id when it is not registered.
    fn name(&self, id: &str) -> String {
        self.registry
            .plugin_name(id, LOCALE)
            .unwrap_or_else(|| id.to_owned())
    }

    fn tell(&self, notification: &str, id: Option<&str>) -> Result<(), ApiError> {
        let arguments = id.map(|id| MessageArgument {
            name: "name".into(),
            value: self.name(id),
        });
        let arguments = arguments.into_iter().collect();
        self.services
            .notifications
            .show(notification.into(), arguments)
    }

    /// The list of the plugins it acts on, or what says there are none.
    fn choose(&self, list: &str, nothing: &str, statuses: &[PluginStatus]) -> Result<(), ApiError> {
        if statuses.is_empty() {
            return self.tell(nothing, None);
        }
        self.services
            .pick_lists
            .show(list.into(), None, PickAnchor::Center)
    }

    async fn run(&self, command: &str, plugin: Option<String>) -> Result<(), ApiError> {
        let project = self.project()?;
        let statuses = project.statuses();
        match (command, plugin) {
            (FREEZE, None) => {
                let drafts: Vec<_> = statuses.into_iter().filter(may_freeze).collect();
                self.choose(TO_FREEZE, NOTHING_TO_FREEZE, &drafts)
            }
            // In a task of the project: a freeze that outlives the limit of the command ends its work.
            (FREEZE, Some(id)) => {
                let freezing =
                    project.in_task(&id, |project, id| async move { project.freeze(&id).await });
                freezing.await?;
                self.tell(FROZEN, Some(&id))
            }
            (UNFREEZE, None) => {
                let frozen: Vec<_> = statuses
                    .into_iter()
                    .filter(|status| status.frozen)
                    .collect();
                self.choose(TO_UNFREEZE, NOTHING_TO_UNFREEZE, &frozen)
            }
            // The frozen version is gone after it: the person says so first.
            (UNFREEZE, Some(id)) => {
                let texts = vec![MessageArgument {
                    name: "name".into(),
                    value: self.name(&id),
                }];
                let arguments = vec![Argument::new(PLUGIN, id)];
                self.services
                    .dialogs
                    .confirm(CONFIRM_UNFREEZE.into(), texts, arguments)
            }
            (UNFREEZE_CONFIRMED, Some(id)) => {
                let unfreezing =
                    project.in_task(
                        &id,
                        |project, id| async move { project.unfreeze(&id).await },
                    );
                unfreezing.await?;
                self.tell(UNFROZEN, Some(&id))
            }
            _ => Err(ApiError::new(
                "commands.unknown",
                PLUGINS_PLUGIN,
                format!("`{command}` with these arguments is not a command of the plugin"),
                format!("{FREEZE} or {UNFREEZE} with an optional `{PLUGIN}`"),
                "report it as a defect of WebCyclone",
            )),
        }
    }
}

fn text(arguments: &[Argument], name: &str) -> Option<String> {
    let argument = arguments.iter().find(|argument| argument.name == name)?;
    match &argument.value {
        Value::Text(text) => Some(text.clone()),
        _ => None,
    }
}

impl CommandHandler for Handler {
    fn run(&self, command: String, args: Vec<Argument>) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(async move { Handler::run(self, &command, text(&args, PLUGIN)).await })
    }
}

impl PickListHandler for Handler {
    fn items(
        &self,
        list: String,
        _context: Option<String>,
    ) -> BoxFuture<'_, Result<Vec<PickItem>, ApiError>> {
        Box::pin(async move {
            let project = self.project()?;
            let statuses = project.statuses().into_iter();
            let (statuses, command): (Vec<_>, _) = match list.as_str() {
                TO_FREEZE => (statuses.filter(may_freeze).collect(), FREEZE),
                _ => (statuses.filter(|status| status.frozen).collect(), UNFREEZE),
            };
            let items = statuses.into_iter().map(|status| PickItem {
                label: Label::Data(self.name(&status.id)),
                detail: Some(status.id.clone()),
                icon: None,
                group_key: None,
                pinned: false,
                command: CommandTarget {
                    command: command.into(),
                    arguments: vec![Argument::new(PLUGIN, status.id)],
                },
            });
            Ok(items.collect())
        })
    }
}
