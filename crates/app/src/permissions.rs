//! What a person answers about the permissions of a third-party plugin (PL-15, docs/decisions/0078).
//!
//! The question never jumps up by itself: while a plugin asks, the window shows a notification with a button, and the
//! button — or the command `app.plugin-permissions`, which the window Plugins gives with the id of a plugin — shows the
//! question. The window of the question on Rune comes with the window of third-party plugins (stage S, station S7): until
//! then the command says that this build has no window for it, and a plugin that asks for permissions waits.
//!
//! No call of a plugin gives permissions (AG-5): the answer is a button of a window, not a command, and the two commands
//! here are refused to every plugin (`core::PERSON_ONLY_COMMANDS`).

use std::{collections::BTreeSet, sync::Arc};

use rust_i18n::t;
use webcyclone_core::{
    NotificationStore, Permission, Runtime, Scope,
    api::{
        commands::Argument, errors::ApiError, manifest::Permissions,
        notifications::Notifications as _, texts::MessageArgument, values::Value,
    },
};
use webcyclone_plugin_host::lifecycle::{Answers, PluginStatus, ProjectPlugins};
use webcyclone_ui::messages::Messages;

use crate::{program::Program, projects::Application};

/// The command that shows the question about the permissions of a plugin: the one named by the argument `plugin`,
/// or the first that asks. A person may ask again a question they answered "Don't Allow".
pub const PLUGIN_PERMISSIONS: &str = "app.plugin-permissions";

/// The command that takes back everything a person allowed the plugin named by the argument `plugin`.
pub const REVOKE_PLUGIN_PERMISSIONS: &str = "app.revoke-plugin-permissions";

/// The notification of the window while a plugin asks; its button is [`PLUGIN_PERMISSIONS`].
pub const PLUGINS_ASK: &str = "app.plugins-ask";

/// The argument of both commands.
pub const PLUGIN_ARGUMENT: &str = "plugin";

/// What the questions of a project need.
#[derive(Clone)]
pub(crate) struct PluginPermissions {
    pub plugins: ProjectPlugins,
    pub answers: Answers,
    pub messages: Messages,
    pub runtime: Arc<dyn Runtime>,
    pub notifications: NotificationStore,
}

/// One line of the question.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PermissionLine {
    pub text: String,
    pub is_new: bool,
    pub is_dangerous: bool,
}

/// The lines of what a plugin asks for, in the order of their kinds; `new` are the ones a person has not allowed.
pub fn lines(requested: &Permissions, new: &BTreeSet<Permission>) -> Vec<PermissionLine> {
    lines_with_programs(requested, new, &[])
}

/// The same, where `programs` are the ones that come with the plugin, with their arguments: a language server it
/// runs from its own folder is its own code, and the line says so (docs/decisions/0084).
pub fn lines_with_programs(
    requested: &Permissions,
    new: &BTreeSet<Permission>,
    programs: &[(String, Vec<String>)],
) -> Vec<PermissionLine> {
    let scope = |scope: &Scope| match scope {
        Scope::Project => None,
        Scope::Path(path) => Some(path.clone()),
    };
    Permission::all(requested)
        .into_iter()
        .map(|permission| {
            let text = match &permission {
                Permission::ReadFiles(place) => match scope(place) {
                    None => t!("permissions.files_read_project").into_owned(),
                    Some(path) => t!("permissions.files_read_path", path = path).into_owned(),
                },
                Permission::WriteFiles(place) => match scope(place) {
                    None => t!("permissions.files_write_project").into_owned(),
                    Some(path) => t!("permissions.files_write_path", path = path).into_owned(),
                },
                Permission::Network(host) => t!("permissions.network", host = host).into_owned(),
                Permission::Process(program) => {
                    let own = programs.iter().find(|(own, _)| own == program);
                    match own {
                        Some((_, arguments)) => {
                            let arguments = arguments.join(" ");
                            t!(
                                "permissions.process_of_plugin",
                                program = program,
                                arguments = arguments
                            )
                            .into_owned()
                        }
                        None => t!("permissions.process", program = program).into_owned(),
                    }
                }
                Permission::ReadClipboard => t!("permissions.clipboard_read").into_owned(),
                Permission::WriteClipboard => t!("permissions.clipboard_write").into_owned(),
                Permission::Secrets => t!("permissions.secrets").into_owned(),
                Permission::Command(command) => {
                    t!("permissions.command", command = command).into_owned()
                }
            };
            PermissionLine {
                text,
                is_new: new.contains(&permission),
                is_dangerous: permission.is_dangerous(),
            }
        })
        .collect()
}

/// The plugin a command names, or the first that asks.
fn plugin_of(args: &[Argument], statuses: &[PluginStatus]) -> Option<PluginStatus> {
    let named = args.iter().find(|arg| arg.name == PLUGIN_ARGUMENT);
    let named = named.and_then(|arg| match &arg.value {
        Value::Text(id) => Some(id.clone()),
        _ => None,
    });
    let mut known = statuses.iter().filter(|status| status.place.is_some());
    match named {
        // The global one is the one that runs (PL-20).
        Some(id) => known
            .filter(|status| status.id == id)
            .min_by_key(|status| status.origin)
            .cloned(),
        None => known.find(|status| status.asking.is_some()).cloned(),
    }
}

impl PluginPermissions {
    /// Shows the notification while a plugin of the project asks, hides it when none does.
    pub(crate) fn follow(&self) {
        let this = self.clone();
        let changes = self.plugins.subscribe();
        self.runtime.spawn(Box::pin(async move {
            loop {
                this.tell_who_asks();
                if changes.recv().await.is_err() {
                    return;
                }
            }
        }));
    }

    fn tell_who_asks(&self) {
        let statuses = self.plugins.statuses();
        // The id with the name, and whether an agent made it: a name alone may read as anything (PL-15, review A of
        // stage 5, docs/decisions/0102).
        let asking: Vec<String> = statuses
            .iter()
            .filter(|status| status.asking.is_some())
            .map(|status| self.asking_plugin(status))
            .collect();
        let told = match asking.is_empty() {
            true => self.notifications.hide(PLUGINS_ASK.into()),
            false => {
                let names = MessageArgument {
                    name: "names".into(),
                    value: asking.join(", "),
                };
                self.notifications.show(PLUGINS_ASK.into(), vec![names])
            }
        };
        if let Err(error) = told {
            self.messages.not_used(vec![error]);
        }
    }

    /// How the notification names a plugin that asks: its name and id, and that an agent made it.
    fn asking_plugin(&self, status: &PluginStatus) -> String {
        let name = status.name.clone().unwrap_or_else(|| status.id.clone());
        // Made by an agent says it all; else whether an agent changed its code.
        match (
            self.made_by_agent(status),
            self.code_changed_by_agent(status),
        ) {
            (true, _) => {
                t!("permissions.asking_of_agent", name = name, id = status.id).into_owned()
            }
            (false, true) => t!(
                "permissions.asking_changed_by_agent",
                name = name,
                id = status.id
            )
            .into_owned(),
            (false, false) => t!("permissions.asking", name = name, id = status.id).into_owned(),
        }
    }

    /// Whether an agent changed the code of the plugin since the person last answered (docs/decisions/0102).
    fn code_changed_by_agent(&self, status: &PluginStatus) -> bool {
        let Some(place) = &status.place else {
            return false;
        };
        self.answers
            .agent_mark(&status.id, place)
            .is_some_and(|mark| mark.code_changed)
    }

    /// Whether an agent of the control API made the plugin (`plugins.create`).
    fn made_by_agent(&self, status: &PluginStatus) -> bool {
        let Some(place) = &status.place else {
            return false;
        };
        self.answers
            .agent_mark(&status.id, place)
            .is_some_and(|mark| mark.created)
    }
}

/// What the person answers a plugin of the project in front that asks: it may do all it asks for, or it is not asked again
/// until that changes (PL-15). The question with its lines is of the windows of third-party plugins (RS-7); an unknown
/// plugin and one that asks for nothing have no answer.
pub fn answer(s: &webcyclone_ui::State, plugin: &str, allow: bool) {
    let Some(project) = crate::projects::active_project(s) else {
        return;
    };
    let args = [Argument::new(PLUGIN_ARGUMENT, plugin)];
    let Some(status) = plugin_of(&args, &project.plugins.statuses()) else {
        return;
    };
    let (Some(place), Some(requested)) = (status.place, status.requested) else {
        return;
    };
    let program = crate::program::of_window(s);
    let (answers, messages) = (program.answers.clone(), project.messages.clone());
    program.spawn(async move {
        let answered = match allow {
            true => answers.allow(&status.id, &place, &requested),
            false => answers.refuse(&status.id, &place, &requested),
        };
        if let Err(error) = answered {
            messages.command_failed(error);
        }
    });
}

/// Takes back everything a person allowed the plugin the command names ([`REVOKE_PLUGIN_PERMISSIONS`]).
pub(crate) fn revoke(
    project: &Application,
    args: &[Argument],
    program: &Program,
) -> Result<(), ApiError> {
    let Some(status) = plugin_of(args, &project.plugins.statuses()) else {
        return Err(unknown_plugin(args));
    };
    let (Some(place), Some(requested)) = (status.place, status.requested) else {
        return Ok(());
    };
    let (answers, messages) = (program.answers.clone(), project.messages.clone());
    program.spawn(async move {
        if let Err(error) = answers.revoke(&status.id, &place, &requested) {
            messages.command_failed(error);
        }
    });
    Ok(())
}

fn unknown_plugin(args: &[Argument]) -> ApiError {
    let named = args.iter().find(|arg| arg.name == PLUGIN_ARGUMENT);
    let named = named.map_or_else(String::new, |arg| format!("{:?}", arg.value));
    let command = REVOKE_PLUGIN_PERMISSIONS;
    webcyclone_core::ErrorCode::PluginUnknown.error(
        t!("permissions.unknown_place", command = command),
        t!("permissions.unknown", plugin = named),
        t!("permissions.unknown_expected"),
        t!("permissions.unknown_fix"),
    )
}
