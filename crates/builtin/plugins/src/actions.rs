//! What a person does to a plugin (PL-18, PL-21, PL-15, docs/decisions/0081): one command for each action, with the
//! id of a plugin as the argument `plugin`, or the selected row of a window as `element`; without one of them —
//! from Find Action — the list of the plugins the action fits, or a notification that none does.
//!
//! The ones that cannot be undone ask first with a confirmation of the core: Unfreeze (the frozen version is
//! removed), Revoke Permissions and Remove (its folder goes to the Trash). Review and Revoke Permissions are the commands of the application that only a
//! person runs (docs/decisions/0078): this plugin is the part of the application where the person runs them.

use webcyclone_plugin_api::{
    commands::Argument,
    errors::ApiError,
    icons::{ActionIcon, Icon},
    pick_lists::{PickAnchor, PickItem},
    plugins::{PluginOrigin, PluginState, PluginSummary, PortState},
    search::CommandTarget,
    texts::{Label, MessageArgument},
};

use crate::{
    ASK_PERMISSIONS, DETAILS, LIST, ORIGIN, PLUGIN, PORT, PORT_ACTIVATE, Plugins, details,
    is_out_of_reach,
    table::{Shown, plugin_of, state_text},
    texts::text,
};

pub(crate) const CONFIRM_UNFREEZE: &str = "plugins.confirm-unfreeze";
pub(crate) const CONFIRM_REVOKE: &str = "plugins.confirm-revoke";
pub(crate) const CONFIRM_REMOVE: &str = "plugins.confirm-remove";

const RELOADED: &str = "plugins.reloaded";
const DISABLED: &str = "plugins.disabled";
const ENABLED: &str = "plugins.enabled";
const FROZEN: &str = "plugins.frozen";
const UNFROZEN: &str = "plugins.unfrozen";

/// The notifications of what was done, and their texts.
pub(crate) const DONE: [(&str, &str); 5] = [
    (RELOADED, "notifications.reloaded"),
    (DISABLED, "notifications.disabled"),
    (ENABLED, "notifications.enabled"),
    (FROZEN, "notifications.frozen"),
    (UNFROZEN, "notifications.unfrozen"),
];

/// An action on a plugin.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Reload,
    Disable,
    Enable,
    Freeze,
    /// Begins the port of the plugin to Rust and starts Claude Code with its task (AG-12, docs/decisions/0130): the
    /// command of the application that does it, with the id.
    Port,
    /// Turns its version in Rust on — the gate of `plugins.port-activate` — by the command of the application, with the
    /// id (AG-15, docs/decisions/0133): after a fall-back and fixed sources, a person turns it on again without an agent.
    TurnOnRust,
    Unfreeze,
    ReviewPermissions,
    RevokePermissions,
    ShowFolder,
    ShowLog,
    /// Records the calls of the plugin in the project as its test (AG-9, docs/decisions/0095).
    Record,
    StopRecording,
    /// Moves its folder to the Trash (docs/decisions/0214): the command of the application that does it.
    Remove,
}

impl Action {
    pub const ALL: [Self; 14] = [
        Self::Reload,
        Self::Disable,
        Self::Enable,
        Self::Freeze,
        Self::Port,
        Self::TurnOnRust,
        Self::Unfreeze,
        Self::ReviewPermissions,
        Self::RevokePermissions,
        Self::ShowLog,
        Self::ShowFolder,
        Self::Record,
        Self::StopRecording,
        Self::Remove,
    ];

    /// The buttons of the window: what a person does often. Everything is in the menu of a row.
    pub const BUTTONS: [Self; 6] = [
        Self::Reload,
        Self::Enable,
        Self::Disable,
        Self::ReviewPermissions,
        Self::ShowLog,
        Self::ShowFolder,
    ];

    /// The menu of a row: the actions in their groups, the one that takes the plugin away the last.
    pub(crate) const MENU: [&[Self]; 6] = [
        &[Self::ShowLog, Self::ShowFolder],
        &[Self::Reload, Self::Enable, Self::Disable],
        &[Self::ReviewPermissions, Self::RevokePermissions],
        &[Self::Freeze, Self::Unfreeze, Self::Port, Self::TurnOnRust],
        &[Self::Record, Self::StopRecording],
        &[Self::Remove],
    ];

    /// The name of the action in its ids.
    fn name(self) -> &'static str {
        match self {
            Self::Reload => "reload",
            Self::Disable => "disable",
            Self::Enable => "enable",
            Self::Freeze => "freeze",
            Self::Port => "port",
            Self::TurnOnRust => "turn-on-rust",
            Self::Unfreeze => "unfreeze",
            Self::ReviewPermissions => "review-permissions",
            Self::RevokePermissions => "revoke-permissions",
            Self::ShowFolder => "show-folder",
            Self::ShowLog => "show-log",
            Self::Record => "record",
            Self::StopRecording => "stop-recording",
            Self::Remove => "remove",
        }
    }

    /// Its command: `plugins.<name>`.
    pub fn command(self) -> &'static str {
        match self {
            Self::Reload => "plugins.reload",
            Self::Disable => "plugins.disable",
            Self::Enable => "plugins.enable",
            Self::Freeze => "plugins.freeze",
            Self::Port => "plugins.port",
            Self::TurnOnRust => "plugins.turn-on-rust",
            Self::Unfreeze => "plugins.unfreeze",
            Self::ReviewPermissions => "plugins.review-permissions",
            Self::RevokePermissions => "plugins.revoke-permissions",
            Self::ShowFolder => "plugins.show-folder",
            Self::ShowLog => "plugins.show-log",
            Self::Record => "plugins.record",
            Self::StopRecording => "plugins.stop-recording",
            Self::Remove => "plugins.remove",
        }
    }

    /// The list of Find Action of the plugins it fits: `plugins.choose-<name>`.
    pub fn list(self) -> &'static str {
        match self {
            Self::Reload => "plugins.choose-reload",
            Self::Disable => "plugins.choose-disable",
            Self::Enable => "plugins.choose-enable",
            Self::Freeze => "plugins.choose-freeze",
            Self::Port => "plugins.choose-port",
            Self::TurnOnRust => "plugins.choose-turn-on-rust",
            Self::Unfreeze => "plugins.choose-unfreeze",
            Self::ReviewPermissions => "plugins.choose-review-permissions",
            Self::RevokePermissions => "plugins.choose-revoke-permissions",
            Self::ShowFolder => "plugins.choose-show-folder",
            Self::ShowLog => "plugins.choose-show-log",
            Self::Record => "plugins.choose-record",
            Self::StopRecording => "plugins.choose-stop-recording",
            Self::Remove => "plugins.choose-remove",
        }
    }

    pub(crate) fn title_key(self) -> &'static str {
        match self {
            Self::Reload => "commands.reload",
            Self::Disable => "commands.disable",
            Self::Enable => "commands.enable",
            Self::Freeze => "commands.freeze",
            Self::Port => "commands.port",
            Self::TurnOnRust => "commands.turn-on-rust",
            Self::Unfreeze => "commands.unfreeze",
            Self::ReviewPermissions => "commands.review-permissions",
            Self::RevokePermissions => "commands.revoke-permissions",
            Self::ShowFolder => "commands.show-folder",
            Self::ShowLog => "commands.show-log",
            Self::Record => "commands.record",
            Self::StopRecording => "commands.stop-recording",
            Self::Remove => "commands.remove",
        }
    }

    pub(crate) fn list_title_key(self) -> &'static str {
        match self {
            Self::Reload => "choose.reload",
            Self::Disable => "choose.disable",
            Self::Enable => "choose.enable",
            Self::Freeze => "choose.freeze",
            Self::Port => "choose.port",
            Self::TurnOnRust => "choose.turn-on-rust",
            Self::Unfreeze => "choose.unfreeze",
            Self::ReviewPermissions => "choose.review-permissions",
            Self::RevokePermissions => "choose.revoke-permissions",
            Self::ShowFolder => "choose.show-folder",
            Self::ShowLog => "choose.show-log",
            Self::Record => "choose.record",
            Self::StopRecording => "choose.stop-recording",
            Self::Remove => "choose.remove",
        }
    }

    /// The notification that it fits no plugin of the project: `plugins.no-<name>`, one for each action, so that
    /// what is said is seen to be about it.
    pub fn nothing(self) -> String {
        format!("plugins.no-{}", self.name())
    }

    pub(crate) fn icon(self) -> Icon {
        Icon::Action(match self {
            Self::Reload => ActionIcon::Refresh,
            Self::Disable => ActionIcon::Disabled,
            Self::Enable => ActionIcon::Run,
            Self::Freeze => ActionIcon::Frozen,
            // Claude Code starts in the terminal with the task.
            Self::Port => ActionIcon::Terminal,
            // The module of the version in Rust.
            Self::TurnOnRust => ActionIcon::Package,
            Self::Unfreeze => ActionIcon::Draft,
            Self::ReviewPermissions => ActionIcon::Locked,
            Self::RevokePermissions => ActionIcon::Stop,
            Self::ShowFolder => return Icon::Directory,
            Self::ShowLog => ActionIcon::Script,
            Self::Record => ActionIcon::History,
            Self::StopRecording => ActionIcon::Stop,
            Self::Remove => ActionIcon::Close,
        })
    }

    pub(crate) fn of_command(command: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|action| action.command() == command)
    }

    pub(crate) fn of_list(list: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|action| action.list() == list)
    }

    /// Whether the action does something to the plugin now. Built-in plugins are a part of the application: none
    /// fits them.
    pub fn fits(self, summary: &PluginSummary) -> bool {
        if summary.origin == PluginOrigin::BuiltIn || summary.owner.is_some() {
            return false;
        }
        let disabled = summary.state == PluginState::Disabled;
        match self {
            Self::Reload => !disabled && !is_out_of_reach(summary),
            Self::Disable => !disabled && summary.state != PluginState::SafeMode,
            Self::Enable => disabled,
            Self::Freeze => {
                !summary.frozen
                    && matches!(
                        summary.state,
                        PluginState::Sleeping | PluginState::WaitsForWindow | PluginState::Running
                    )
            }
            // A draft is frozen first; one that failed or is off is not ported.
            Self::Port => matches!(
                summary.state,
                PluginState::Sleeping | PluginState::WaitsForWindow | PluginState::Running
            ),
            // A frozen global plugin whose port is begun and not on: begun, out of date, fallen back.
            Self::TurnOnRust => {
                summary.frozen
                    && summary.origin == PluginOrigin::Global
                    && matches!(
                        summary.port,
                        PortState::Project | PortState::Stale(_) | PortState::FellBack(_)
                    )
                    && matches!(
                        summary.state,
                        PluginState::Sleeping | PluginState::WaitsForWindow | PluginState::Running
                    )
            }
            Self::Unfreeze => summary.frozen,
            Self::ReviewPermissions => {
                !disabled && !summary.permissions.is_empty() && !is_out_of_reach(summary)
            }
            Self::RevokePermissions => summary.permissions.iter().any(|line| line.granted),
            Self::ShowFolder => summary.folder.is_some(),
            Self::ShowLog => !is_out_of_reach(summary),
            Self::Record => {
                summary.recording.is_none()
                    && matches!(
                        summary.state,
                        PluginState::Sleeping | PluginState::WaitsForWindow | PluginState::Running
                    )
            }
            Self::StopRecording => summary.recording.is_some(),
            // Also one that is not read: its folder is what goes.
            Self::Remove => summary.folder.is_some(),
        }
    }
}

/// The items of the list of an action: the plugins it fits.
pub(crate) fn items(action: Action, rows: &[Shown]) -> Vec<PickItem> {
    let fitting = rows.iter().filter(|row| action.fits(&row.summary));
    fitting
        .map(|row| PickItem {
            label: Label::Data(row.summary.name.clone()),
            detail: Some(format!("{} · {}", row.summary.id, state_text(&row.summary))),
            icon: None,
            group_key: None,
            pinned: false,
            command: CommandTarget {
                command: action.command().into(),
                arguments: vec![Argument::new(PLUGIN, row.summary.id.clone())],
            },
        })
        .collect()
}

impl Plugins {
    /// The action on the plugin named by `plugin`, else by the selected row or node `element` when it is one of a
    /// plugin, else the list of the plugins it fits.
    pub(crate) async fn act(
        &self,
        action: Action,
        named: Option<String>,
        element: Option<String>,
    ) -> Result<(), ApiError> {
        let rows = self.rows()?;
        let id = named.or_else(|| {
            let element = element.as_deref()?;
            let id = plugin_of(element);
            let known = rows.iter().any(|row| row.summary.id == id);
            known.then(|| id.to_owned())
        });
        // The button Stop of the notification of a recording names no plugin: the one recorded, when it is one.
        let only = || {
            let mut fitting = rows.iter().filter(|row| action.fits(&row.summary));
            let first = fitting.next()?;
            fitting.next().is_none().then(|| first.summary.id.clone())
        };
        let id = id.or_else(|| (action == Action::StopRecording).then(only).flatten());
        let Some(id) = id else {
            return self.choose_for(action, &rows);
        };
        let name = rows
            .iter()
            .find(|row| row.summary.id == id)
            .map_or_else(|| id.clone(), |row| row.summary.name.clone());
        let plugins = &self.host.plugins;
        match action {
            Action::Reload => {
                plugins.reload(id.clone()).await?;
                self.tell(RELOADED, &name)
            }
            Action::Disable => {
                plugins.set_enabled(id.clone(), false).await?;
                self.tell(DISABLED, &name)
            }
            Action::Enable => {
                plugins.set_enabled(id.clone(), true).await?;
                self.tell(ENABLED, &name)
            }
            Action::Freeze => {
                plugins.freeze(id.clone()).await?;
                self.tell(FROZEN, &name)
            }
            // The application begins the port and starts Claude Code with the task, and says where the task is.
            Action::Port => self
                .host
                .commands
                .execute(PORT.into(), vec![Argument::new(PLUGIN, id)]),
            // The application runs the gate and says what became of it.
            Action::TurnOnRust => self
                .host
                .commands
                .execute(PORT_ACTIVATE.into(), vec![Argument::new(PLUGIN, id)]),
            // The frozen version is gone after it: the person says so first.
            Action::Unfreeze => self.confirm(CONFIRM_UNFREEZE, &id, &name),
            Action::ReviewPermissions => self
                .host
                .commands
                .execute(ASK_PERMISSIONS.into(), vec![Argument::new(PLUGIN, id)]),
            Action::RevokePermissions => self.confirm(CONFIRM_REVOKE, &id, &name),
            Action::Remove => {
                // A plugin of the project with the id of a global one is the row that was selected, not the other.
                let mut rows = rows.iter().filter(|row| row.summary.id == id);
                let selected = rows.clone().find(|row| Some(&row.row) == element.as_ref());
                match selected.or_else(|| rows.next()) {
                    Some(row) => self.confirm_removal(&row.summary),
                    None => Ok(()),
                }
            }
            Action::ShowFolder => plugins.show_folder(id).await,
            // The window of the project tells the person that the plugin is recorded, and where the recording is
            // kept when it ends, also for a recording an agent started (docs/decisions/0095).
            Action::Record => plugins.start_recording(id).await.map(|_| ()),
            Action::StopRecording => plugins.stop_recording(id).await.map(|_| ()),
            // The window Plugin with the lines of its console.
            Action::ShowLog => {
                self.choose(&id);
                // Its row in the window Plugins too, so that the two windows agree.
                self.host.tool_windows.select(LIST.into(), id.clone())?;
                self.host.tool_windows.show(DETAILS.into(), true)?;
                let node = details::node_id(&id, details::CONSOLE);
                self.host.tool_windows.select(DETAILS.into(), node)
            }
        }
    }

    /// See [`crate::UNFREEZE_CONFIRMED`].
    pub(crate) async fn unfreeze_now(&self, id: &str) -> Result<(), ApiError> {
        let name = self
            .find(id)?
            .map_or_else(|| id.to_owned(), |row| row.summary.name);
        self.host.plugins.unfreeze(id.to_owned()).await?;
        self.tell(UNFROZEN, &name)
    }

    fn choose_for(&self, action: Action, rows: &[Shown]) -> Result<(), ApiError> {
        if rows.iter().any(|row| action.fits(&row.summary)) {
            return self
                .host
                .pick_lists
                .show(action.list().into(), None, PickAnchor::Center);
        }
        let what = MessageArgument {
            name: "action".into(),
            value: text(action.list_title_key()),
        };
        self.host.notifications.show(action.nothing(), vec![what])
    }

    fn confirm(&self, confirmation: &str, id: &str, name: &str) -> Result<(), ApiError> {
        let texts = vec![MessageArgument {
            name: "name".into(),
            value: name.to_owned(),
        }];
        let arguments = vec![Argument::new(PLUGIN, id)];
        self.host
            .dialogs
            .confirm(confirmation.into(), texts, arguments)
    }

    /// The folder is named: another plugin may have the same name, and the same id in the project.
    fn confirm_removal(&self, summary: &PluginSummary) -> Result<(), ApiError> {
        let text = |name: &str, value: &str| MessageArgument {
            name: name.into(),
            value: value.to_owned(),
        };
        let folder = summary.folder.as_deref().unwrap_or_default();
        let texts = vec![text("name", &summary.name), text("folder", folder)];
        let origin = match summary.origin {
            PluginOrigin::Project => "project",
            PluginOrigin::Global | PluginOrigin::BuiltIn => "global",
        };
        let arguments = vec![
            Argument::new(PLUGIN, summary.id.clone()),
            Argument::new(ORIGIN, origin),
        ];
        let dialogs = &self.host.dialogs;
        dialogs.confirm(CONFIRM_REMOVE.into(), texts, arguments)
    }

    fn tell(&self, notification: &str, name: &str) -> Result<(), ApiError> {
        let name = MessageArgument {
            name: "name".into(),
            value: name.to_owned(),
        };
        self.host
            .notifications
            .show(notification.into(), vec![name])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// UI-1, UI-23 (docs/decisions/0214): every action is in the menu of a row, once, and the buttons are some of them.
    #[test]
    fn s7_ui1_ui23_every_action_is_in_the_menu_of_a_row() {
        let menu: Vec<Action> = Action::MENU.concat();
        assert_eq!(menu.len(), Action::ALL.len());
        for action in Action::ALL {
            assert!(menu.contains(&action), "{action:?}");
        }
        assert_eq!(menu.last(), Some(&Action::Remove));
        assert!(!Action::BUTTONS.contains(&Action::Remove));
    }
}
