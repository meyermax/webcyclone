//! What the main thread of the application owns in this probe: a stand-in for the registry of the core and the
//! open projects. In the product it is `&mut App`; a method that needs it runs on the main thread (GPUI) and
//! nowhere else.

use std::path::PathBuf;

use serde::Serialize;

/// The commands only a person runs (`core::PERSON_ONLY_COMMANDS` of the product at 4e56b8f, AG-5,
/// docs/decisions/0078, 0081, 0084). A copy: the probe does not depend on the core.
pub const PERSON_ONLY_COMMANDS: [&str; 13] = [
    "app.plugin-permissions",
    "app.revoke-plugin-permissions",
    "app.trust-project",
    "plugins.reload",
    "plugins.disable",
    "plugins.enable",
    "plugins.freeze",
    "plugins.unfreeze",
    "plugins.unfreeze-confirmed",
    "plugins.review-permissions",
    "plugins.revoke-permissions",
    "plugins.revoke-confirmed",
    "plugins.show-folder",
];

/// The commands of the core that read or write the clipboard of the system: an agent gets neither (AG-5, plan of
/// stage 5, "what is not included"). The keymap of the product binds these three.
pub const CLIPBOARD_COMMANDS: [&str; 3] = ["editor.cut", "editor.copy", "editor.paste"];

#[derive(Clone, Debug, Serialize, schemars::JsonSchema)]
pub struct PluginInfo {
    /// The identifier of the plugin: `acme.hello`.
    pub id: String,
    /// Its version from `plugin.toml`.
    pub version: String,
    /// `sleeping`, `active`, `failed`, `disabled` (by a person), `waiting` (for a person to answer about
    /// permissions).
    pub state: String,
    /// `global` (the folder of the settings) or `project` (`.webcyclone/plugins` of a project).
    pub scope: String,
    /// The root of the project for a project plugin.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub project: Option<String>,
    /// Runs from its snapshot (PL-21).
    pub frozen: bool,
    /// Calls since the start.
    pub calls: u64,
}

pub struct State {
    pub pid: u32,
    pub safe_mode: bool,
    pub projects: Vec<PathBuf>,
    pub plugins: Vec<PluginInfo>,
    /// The commands of the registry.
    pub commands: Vec<String>,
    /// The commands that answer a confirmation: they run from their question only (review C, C-11).
    pub confirmation_answers: Vec<String>,
    /// What `commands.execute` ran, in order: what the tests look at.
    pub executed: Vec<String>,
    /// Told the open projects when they change: the server answers `app.info` with them and ends the requests of
    /// a project that closed.
    pub on_projects: Option<Box<dyn Fn(Vec<String>) + Send>>,
}

impl State {
    /// Three example plugins of the SDK, two projects, the commands a test needs.
    pub fn sample(pid: u32, safe_mode: bool, projects: Vec<PathBuf>) -> Self {
        let plugin = |id: &str, state: &str, calls| PluginInfo {
            id: id.to_owned(),
            version: "0.1.0".to_owned(),
            state: state.to_owned(),
            scope: "global".to_owned(),
            project: None,
            frozen: false,
            calls,
        };
        let mut commands: Vec<String> = [
            "acme.hello.say-hello",
            "acme.todo.refresh",
            "editor.save",
            "editor.format",
            "acme.todo.delete-all-confirmed",
        ]
        .iter()
        .map(|command| (*command).to_owned())
        .collect();
        commands.extend(
            PERSON_ONLY_COMMANDS
                .iter()
                .map(|command| (*command).to_owned()),
        );
        commands.extend(
            CLIPBOARD_COMMANDS
                .iter()
                .map(|command| (*command).to_owned()),
        );
        Self {
            pid,
            safe_mode,
            projects,
            plugins: match safe_mode {
                // PL-19: no third-party plugin is looked for.
                true => Vec::new(),
                false => vec![
                    plugin("acme.hello", "active", 3),
                    plugin("acme.todo", "sleeping", 0),
                    plugin("acme.no-console", "waiting", 0),
                ],
            },
            commands,
            confirmation_answers: vec!["acme.todo.delete-all-confirmed".to_owned()],
            executed: Vec::new(),
            on_projects: None,
        }
    }
}
