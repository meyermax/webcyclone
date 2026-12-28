//! What the program itself adds through the extension points: the plugin `app` (UI-8, docs/decisions/0038, 0040) — the
//! commands of the set of projects, the question whether a project is trusted (SEC-2) and the setting that opens the
//! projects of the last run again (REL-3). The commands of `main` about agents, permissions, recordings and ports come
//! with their stations.

use std::sync::Arc;

use webcyclone_core::api::{
    BoxFuture, Handlers, Plugin, VERSION,
    command_handler::CommandHandler,
    commands::{Argument, Command, Parameter},
    diagnostics::Severity,
    dialogs::TextPrompt,
    errors::ApiError,
    manifest::{Contribution, Manifest, StringResource},
    notifications::Notification,
    settings::Setting,
    values::{Value, ValueKind},
};
use webcyclone_view_api::{MainThreadCommands, MainThreadRequests, main_thread_commands};

/// Command that ends the application.
pub const QUIT: &str = "app.quit";
/// Command that asks the system for a file or a directory and opens it (U23).
pub const OPEN: &str = "app.open";
/// Command that asks the system for a directory and opens it as a project (UI-8).
pub const OPEN_PROJECT: &str = "app.open-project";
/// Command that opens the directory `path` as a project, or brings its window to the front (G26).
pub const OPEN_DIRECTORY: &str = "app.open-directory";
/// Command that asks for the address of a repository and opens its clone as a project (G50).
pub const CLONE: &str = "app.clone-repository";
/// Command that makes a new project of a template (UI-04).
pub const NEW_PROJECT: &str = "app.new-project";
/// Command that asks for a name and saves the project of the window as a template with it (UI-05), and the one that hears the
/// name: [`TEXT`].
pub const SAVE_TEMPLATE: &str = "app.save-as-template";
pub(super) const SAVE_TEMPLATE_AS: &str = "app.save-as-template-called";
pub(super) const TEMPLATE_PROMPT: &str = "app.template-name";
pub(super) const SAVED: &str = "app.template-saved";
/// Command that shows the projects opened before; one of them opens, or comes to the front if it is open.
pub const RECENT_PROJECTS: &str = "app.recent-projects";
/// Command that asks the person whether the project is trusted (SEC-2).
pub const TRUST_PROJECT: &str = "app.trust-project";
/// Command that asks what the project of the window is called (UI-10), and the one that hears the answer: [`TEXT`]; an empty
/// one takes the name of the directory again.
pub const RENAME: &str = "app.rename-project";
pub(super) const RENAME_TO: &str = "app.rename-project-to";
pub(super) const TEXT: &str = "text";
pub(super) const NAME_PROMPT: &str = "app.project-name";
/// Command that closes the project of the window, after the question about its documents.
pub const CLOSE_PROJECT: &str = "app.close-project";
/// Commands that close every open project, or every one but the one of the window (U41); each window asks about its own
/// documents.
pub const CLOSE_ALL: &str = "app.close-all-projects";
pub const CLOSE_OTHERS: &str = "app.close-other-projects";
/// Command that says that anything on the disk may have changed: the tree, the open files and the plugins read it again
/// (U41).
pub const RELOAD_ALL: &str = "app.reload-all-from-disk";
/// Commands that show the log of the program, and an archive with it and the facts about the build (U41).
pub const SHOW_LOG: &str = "app.show-log";
pub const COLLECT_LOGS: &str = "app.collect-logs";
/// Commands that bring the next and the previous project to the front, round (UI-8).
pub const NEXT_PROJECT: &str = "app.next-project";
pub const PREVIOUS_PROJECT: &str = "app.previous-project";
/// Command that puts the command `webcyclone` where a terminal finds it (U20): the program behind the windows has it, the
/// menu of the system shows it.
pub const CREATE_LAUNCHER: &str = "app.create-launcher";

/// The setting that decides whether the start opens the projects of the last run (docs/decisions/0041): read from the
/// settings of the person only.
pub const REOPEN_PROJECTS: &str = "app.reopen-projects";

/// The settings of the end (UI-128): the program asks each time before it quits; what runs in the terminals and the runs is
/// stopped without a question when its project closes.
pub const CONFIRM_QUIT: &str = "app.confirm-quit";
pub const STOP_PROGRAMS: &str = "app.stop-programs-at-close";

/// The parameter of [`OPEN_DIRECTORY`].
pub(super) const PATH: &str = "path";

/// Where the plugin is: in a project, or in the windows that are not the window of a project put together — the one
/// without a project and the ones of the projects that wait (docs/decisions/0044).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Scope {
    Project,
    Process,
}

/// The plugin, and its commands for the window that does them.
pub fn plugin(scope: Scope) -> (Plugin, MainThreadRequests) {
    let (main_thread, requests) = main_thread_commands();
    let commands = [
        (QUIT, "commands.quit"),
        (NEW_PROJECT, "commands.new_project"),
        (OPEN, "commands.open"),
        (OPEN_PROJECT, "commands.open_project"),
        (CLONE, "commands.clone_repository"),
        (RECENT_PROJECTS, "commands.recent_projects"),
        (TRUST_PROJECT, "commands.trust_project"),
        (RENAME, "commands.rename_project"),
        (SAVE_TEMPLATE, "commands.save_as_template"),
        (CLOSE_PROJECT, "commands.close_project"),
        (CLOSE_ALL, "commands.close_all_projects"),
        (CLOSE_OTHERS, "commands.close_other_projects"),
        (RELOAD_ALL, "commands.reload_all_from_disk"),
        (SHOW_LOG, "commands.show_log"),
        (COLLECT_LOGS, "commands.collect_logs"),
        (NEXT_PROJECT, "commands.next_project"),
        (PREVIOUS_PROJECT, "commands.previous_project"),
    ];
    // Of a project that is put together.
    let commands = commands.into_iter().filter(|(id, _)| {
        scope == Scope::Project || ![TRUST_PROJECT, RELOAD_ALL, RENAME, SAVE_TEMPLATE].contains(id)
    });
    let mut contributions: Vec<Contribution> = commands
        .map(|(id, title_key)| {
            Command {
                id: id.into(),
                title_key: title_key.into(),
                condition: None,
                parameters: Vec::new(),
            }
            .into()
        })
        .collect();
    if scope == Scope::Project {
        for (id, title_key, name) in [
            (OPEN_DIRECTORY, "commands.open_directory", PATH),
            (RENAME_TO, "commands.rename_project", TEXT),
            (SAVE_TEMPLATE_AS, "commands.save_as_template", TEXT),
        ] {
            let command = Command {
                id: id.into(),
                title_key: title_key.into(),
                condition: None,
                parameters: vec![Parameter {
                    name: name.into(),
                    kind: ValueKind::Text,
                    required: true,
                }],
            };
            contributions.push(command.into());
        }
        for (id, title_key, placeholder_key, command) in [
            (
                NAME_PROMPT,
                "commands.rename_project",
                "rename_project.placeholder",
                RENAME_TO,
            ),
            (
                TEMPLATE_PROMPT,
                "commands.save_as_template",
                "project_template.placeholder",
                SAVE_TEMPLATE_AS,
            ),
        ] {
            let prompt = TextPrompt {
                id: id.into(),
                title_key: title_key.into(),
                placeholder_key: Some(placeholder_key.into()),
                command: command.into(),
            };
            contributions.push(prompt.into());
        }
        let saved = Notification {
            id: SAVED.into(),
            severity: Severity::Information,
            text_key: "project_template.saved".into(),
            actions: Vec::new(),
        };
        contributions.push(saved.into());
    }
    let switches = [
        (REOPEN_PROJECTS, "settings.reopen_projects", true),
        (
            super::branch_tabs::SETTING,
            "settings.tabs_of_branches",
            true,
        ),
        (CONFIRM_QUIT, "settings.confirm_quit", false),
        (STOP_PROGRAMS, "settings.stop_programs_at_close", false),
    ];
    contributions.extend(switches.map(|(key, description, default)| {
        Contribution::from(Setting {
            key: key.into(),
            kind: ValueKind::Boolean,
            default: Value::Boolean(default),
            description_key: description.into(),
            choices: Vec::new(),
            program: false,
        })
    }));
    contributions.extend(super::where_to::contributions());
    let manifest = Manifest {
        id: "app".into(),
        name_key: "plugin.application".into(),
        version: env!("CARGO_PKG_VERSION").into(),
        api_version: VERSION.into(),
        contributions,
        strings: vec![StringResource {
            locale: "en".into(),
            toml: include_str!("../../locales/en.toml").into(),
        }],
        author: None,
        implementation: None,
        main: None,
        activation: Vec::new(),
        permissions: None,
    };
    let handlers = Handlers {
        command_handler: Some(Arc::new(AppCommands(main_thread))),
        ..Handlers::default()
    };
    (Plugin { manifest, handlers }, requests)
}

/// The window does every command of the plugin on the main thread.
struct AppCommands(MainThreadCommands);

impl CommandHandler for AppCommands {
    fn run(&self, command: String, args: Vec<Argument>) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(self.0.run(command, args))
    }
}
