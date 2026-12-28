//! Installs a third-party plugin from a folder that the person chooses, and removes one (PL-18, PL-20, U17,
//! docs/decisions/0214): the commands behind the buttons of the window Plugins. Only a person runs them
//! (`core::PERSON_ONLY_COMMANDS`).
//!
//! The folder is looked at, the person reads what would come and what it will ask for, and then it is copied
//! (`webcyclone_plugin_host::install`). Installing allows nothing: the plugin asks for its permissions as any other.

use std::path::{Path, PathBuf};

use rune::{FileDialogOptions, FileDialogResult, Tx};
use rust_i18n::t;
use webcyclone_core::{
    ErrorCode, GrantPlace, NotificationStore,
    api::{
        commands::Argument, errors::ApiError, notifications::Notifications as _,
        texts::MessageArgument, values::Value,
    },
};
use webcyclone_plugin_host::{
    install::{self, Package},
    lifecycle::{Origin, PluginStatus, ProjectPlugins},
};
use webcyclone_ui::{
    State,
    bell::Bell,
    consents::{Answer, Consent, Consents},
};

use crate::{
    agent_changes::SavedFile,
    permissions::{self, PLUGIN_ARGUMENT, folder_of_a_person, name_to_ask},
    program::{self, Program},
    projects::Application,
};

/// Asks the person for a folder and installs the plugin in it.
pub const INSTALL_PLUGIN: &str = "app.install-plugin";
/// Moves the folder of the plugin named by the arguments `plugin` and `origin` to the Trash.
pub const REMOVE_PLUGIN: &str = "app.remove-plugin";
/// The argument of [`REMOVE_PLUGIN`]: `global` or `project`.
pub const ORIGIN_ARGUMENT: &str = "origin";

pub const PLUGIN_INSTALLED: &str = "app.plugin-installed";
pub const PLUGIN_REMOVED: &str = "app.plugin-removed";

/// Shows the dialog of the system for a folder.
pub(crate) fn ask_for_a_folder(here: PathBuf, tx: &mut Tx) {
    let options = FileDialogOptions {
        title: t!("plugin_folders.choose").into_owned(),
        confirm_label: Some(t!("plugin_folders.choose_confirm").into_owned()),
        ..FileDialogOptions::default()
    };
    tx.open_folder(
        options,
        move |s: &mut State, chosen: FileDialogResult, _| {
            let Some(project) = crate::projects::project_of(&here, s) else {
                return;
            };
            match chosen {
                Ok(Some(folder)) => install(s, &project, folder),
                Ok(None) => {}
                Err(error) => project.messages.command_failed(not_chosen(&error)),
            }
        },
    );
}

/// Looks at the folder, asks the person, and copies it. In the background: it reads and writes the disk.
pub fn install(s: &State, project: &Application, folder: PathBuf) {
    let (program, bell) = (program::of_window(s), s.bell.clone());
    let installing = Installing {
        found: project.plugins.clone(),
        notifications: project.services.notifications.clone(),
        plugins: program.user.as_ref().map(|user| user.plugins()),
        process: program.plugins(),
        saves: program.changes().saves(),
    };
    let consents = project.consents.clone();
    let messages = project.messages.clone();
    program.spawn(async move {
        if let Err(error) = installing.install(&folder, &consents, bell).await {
            messages.command_failed(error);
        }
    });
}

struct Installing {
    /// The plugins of the project it is asked in.
    found: ProjectPlugins,
    notifications: NotificationStore,
    /// The folder of the global plugins; `None` without the files of the user.
    plugins: Option<PathBuf>,
    process: Option<webcyclone_plugin_host::lifecycle::ProcessPlugins>,
    saves: SavedFile,
}

impl Installing {
    async fn install(
        &self,
        folder: &Path,
        consents: &Consents,
        bell: Bell,
    ) -> Result<(), ApiError> {
        let Some(plugins) = &self.plugins else {
            return Err(crate::agent_changes::no_settings());
        };
        let package = install::look(folder, plugins)?;
        let before = self.installed(&package.id);
        let waiting = consents.ask(self.consent(&package, before.as_ref()), bell);
        if !matches!(waiting.answer().await, Some(Answer::Allowed(_))) {
            return Ok(());
        }
        // "Also for its later code" was said about the one that goes: this one asks (docs/decisions/0214).
        if let (Some(before), Some(process)) = (before, &self.process) {
            let answers = process.answers();
            answers.went(&package.id, &GrantPlace::Global, before.code);
        }
        let target = install::copy(&package, plugins).await?;
        // It is the person's, not of whatever agent changes the settings next (docs/decisions/0094).
        (self.saves)(&target);
        self.look_again(&package.id, &target);
        let name = name_to_ask(&package.id, package.name.as_deref());
        self.tell(PLUGIN_INSTALLED, &name)
    }

    /// What is there under the id among the global plugins.
    fn installed(&self, id: &str) -> Option<PluginStatus> {
        let mut statuses = self.found.statuses().into_iter();
        statuses.find(|status| status.id == id && status.origin == Origin::Global)
    }

    /// The watcher of the folder sees it too; nobody waits for it.
    fn look_again(&self, id: &str, folder: &Path) {
        self.found.look_again(id);
        if let Some(process) = &self.process {
            process.saw(folder);
        }
    }

    fn tell(&self, notification: &str, name: &str) -> Result<(), ApiError> {
        let name = MessageArgument {
            name: "name".into(),
            value: name.to_owned(),
        };
        self.notifications.show(notification.into(), vec![name])
    }

    fn consent(&self, package: &Package, before: Option<&PluginStatus>) -> Consent {
        let name = name_to_ask(&package.id, package.name.as_deref());
        let who = t!(
            "permissions.who",
            name = name,
            id = package.id,
            version = package.version
        );
        let from = folder_of_a_person(&package.from);
        let megabytes = |bytes: u64| format!("{:.1}", bytes as f64 / 1_000_000.);
        let mut lines = vec![
            t!(
                "plugin_folders.what",
                files = package.files(),
                size = megabytes(package.bytes)
            )
            .into_owned(),
        ];
        // What it will ask for, in the words of that question.
        let programs = &package.programs;
        let asks =
            permissions::lines_with_programs(&package.requested, &Default::default(), programs);
        match asks.is_empty() {
            true => lines.push(t!("plugin_folders.asks_for_nothing").into_owned()),
            false => {
                lines.push(t!("plugin_folders.will_ask").into_owned());
                lines.extend(asks.into_iter().map(|line| format!("– {}", line.text)));
            }
        }
        if let Some(before) = before {
            let version = before.version.as_deref().unwrap_or("?");
            lines.push(t!("plugin_folders.replaces", version = version).into_owned());
        }
        Consent {
            about: format!("install {}", package.id),
            title: t!("plugin_folders.install", name = name).into_owned(),
            who: std::iter::once(who.into_owned())
                .chain(permissions::made_by(&package.id, package.author.as_deref()))
                .chain([t!("plugin_folders.from", folder = from).into_owned()])
                .collect(),
            lines,
            note: t!("plugin_folders.note").into_owned(),
            allow: t!("plugin_folders.confirm").into_owned(),
            refuse: t!("plugin_folders.cancel").into_owned(),
            ..Consent::default()
        }
    }
}

/// Removes the plugin that the arguments name ([`REMOVE_PLUGIN`]); the window Plugins asked the person.
pub(crate) fn remove(
    project: &Application,
    args: &[Argument],
    program: &Program,
) -> Result<(), ApiError> {
    let named = |name: &str| {
        let argument = args.iter().find(|argument| argument.name == name)?;
        match &argument.value {
            Value::Text(text) => Some(text.as_str()),
            _ => None,
        }
    };
    let origin = match named(ORIGIN_ARGUMENT) {
        Some("project") => Origin::Project,
        _ => Origin::Global,
    };
    let id = named(PLUGIN_ARGUMENT).unwrap_or_default();
    let mut statuses = project.plugins.statuses().into_iter();
    let status = statuses.find(|status| status.id == id && status.origin == origin);
    let Some(status) = status else {
        return Err(permissions::unknown_plugin(REMOVE_PLUGIN, args));
    };
    let removing = Installing {
        found: project.plugins.clone(),
        notifications: project.services.notifications.clone(),
        plugins: None,
        process: program.plugins(),
        saves: program.changes().saves(),
    };
    let (answers, messages) = (program.answers.clone(), project.messages.clone());
    program.spawn(async move {
        let removed = removing.remove(&status, &answers).await;
        if let Err(error) = removed {
            messages.command_failed(error);
        }
    });
    Ok(())
}

impl Installing {
    async fn remove(
        &self,
        status: &PluginStatus,
        answers: &webcyclone_plugin_host::lifecycle::Answers,
    ) -> Result<(), ApiError> {
        install::remove(&status.id, &status.folder).await?;
        if status.origin == Origin::Global {
            (self.saves)(&status.folder);
        }
        // Not before: while the folder is there, the plugin is.
        let forgotten = match &status.place {
            Some(place) => answers.forget(&status.id, place),
            None => Ok(()),
        };
        self.look_again(&status.id, &status.folder);
        let name = name_to_ask(&status.id, status.name.as_deref());
        self.tell(PLUGIN_REMOVED, &name)?;
        forgotten
    }
}

fn not_chosen(error: &dyn std::fmt::Display) -> ApiError {
    ErrorCode::PluginNotInstalled.error(
        t!("plugin_folders.dialog"),
        error.to_string(),
        t!("plugin_folders.dialog_expected"),
        t!("plugin_folders.dialog_fix"),
    )
}
