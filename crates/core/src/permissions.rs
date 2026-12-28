//! What a third-party plugin needs to call each function of the world (PL-14, SEC-1): data that the host
//! checks a call against (docs/decisions/0078), that the guide and the window Plugins show. A built-in plugin
//! is not checked. Every function of every interface that the world imports has a rule, and only those: the
//! test reads the WIT files (docs/decisions/0070).
//!
//! - [`Permission`]: one thing a person allows, as the question lists it and the file of the answers keeps it;
//! - [`GrantsFile`], [`decide`]: what a person answered and what a plugin runs with (PL-15);
//! - the checks that need no disk: [`allows_program`], [`allows_host`], [`allows_command`], and
//!   [`Registry::may_run`](crate::Registry::may_run), [`Registry::may_reach`](crate::Registry::may_reach) for the
//!   language servers that plugins describe.

use std::fmt;

mod agents;
mod grants;
mod model;

pub use agents::{AGENT_MARKS_FILE, AgentMark, AgentMarksFile};
pub use grants::{Answer, GRANTS_FILE, Grant, GrantPlace, GrantsFile, decide};
pub use model::{
    Permission, Scope, allows_command, allows_host, allows_program, fingerprint, granted_of,
    host_of, line_of, not_granted,
};

/// What a call needs besides being made by a third-party plugin.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Need {
    /// Nothing.
    Nothing,
    /// What the call names or reaches is the plugin's own: a contribution (`permissions.foreign-contribution`),
    /// a number that a service gave it, its data, its mark.
    Own,
    /// `files.read` or `files.write` with a place that has the file, by its real path.
    ReadFiles,
    /// `files.write` with a place that has the file, by its real path.
    WriteFiles,
    /// `processes` with the program as the command names it; a program of the project only while the project
    /// is trusted.
    Process,
    /// `network` with the host of the link.
    Network,
    ReadClipboard,
    WriteClipboard,
    Secrets,
    /// The plugin's own commands and the commands of the core that only show something or ask the user:
    /// nothing; others: `commands` with the id.
    CommandOfOthers,
    /// The plugin's own settings and the ones of the core: nothing; the ones of another plugin are refused
    /// (`permissions.foreign-setting`).
    SettingOfOthers,
    /// Refused to third-party plugins: the point is for built-in plugins only.
    BuiltInOnly,
}

impl fmt::Display for Need {
    /// What the guide and the window Plugins say.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Nothing => "nothing",
            Self::Own => "its own contribution, number or data",
            Self::ReadFiles => "files: read",
            Self::WriteFiles => "files: write",
            Self::Process => "processes: the program",
            Self::Network => "network: the host",
            Self::ReadClipboard => "clipboard: read",
            Self::WriteClipboard => "clipboard: write",
            Self::Secrets => "secrets",
            Self::CommandOfOthers => "commands: a command of another plugin",
            Self::SettingOfOthers => "nothing; a setting of another plugin is refused",
            Self::BuiltInOnly => "built-in plugins only",
        })
    }
}

/// The commands of the core that a plugin runs without the permission `commands`: they only show something and
/// change nothing (`commands.wit`). `ui.select-theme` writes the settings of the user and `app.trust-project`
/// asks the question that gives a project its rights: neither is here (docs/decisions/0084).
pub const SHOWING_COMMANDS: [&str; 1] = ["editor.open-file"];

/// The commands that only a person runs: they give and take back permissions and the trust, switch plugins on and
/// off, freeze, reload, show, record and port them, roll back the changes of agents as the person, start an agent,
/// allow the download of the compiler of Rust, move, delete or bring in the files of the project, start another application with
/// a file, and change whether a file may be written, so a
/// plugin never runs them or names them, whatever it is allowed (AG-5, docs/decisions/0078, 0081, 0084, 0094, 0095,
/// 0111). The windows of the application have them.
pub const PERSON_ONLY_COMMANDS: &[&str] = &[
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
    // Bring a plugin from a folder of the computer, and take one away (docs/decisions/0214).
    "app.install-plugin",
    "plugins.remove",
    "plugins.remove-confirmed",
    "app.remove-plugin",
    // A rollback of the person in the repository of the configuration: an agent may roll back the changes of agents
    // as itself, never as the person (docs/decisions/0094).
    "app.roll-back-agent-change",
    "app.undo-agent-changes",
    "app.redo-agent-changes",
    "plugins.record",
    "plugins.stop-recording",
    // Starts a program — Claude Code — in a tab of the terminal: an agent would start a second agent (decision 6 of
    // docs/decisions/0111).
    "agent.start-claude-code",
    // The same when none runs, and what a person writes to it (L10, docs/decisions/0212).
    "agent.open-claude-code",
    "agent.insert-reference",
    // The answers of the person to its edits (L11).
    "app.accept-agent-edit",
    "app.reject-agent-edit",
    "app.reject-agent-edit-with",
    "app.reject-agent-edit-saying",
    // The sessions of the person with it (L38).
    "agent.open-session",
    "agent.forget-session",
    "agent.start-in-worktree",
    "agent.begin-in-directory",
    "git.new-worktree-for-an-agent",
    // Requests to the agent as the person (L35).
    "agent.actions",
    "agent.ask",
    "agent.fix-problem",
    "agent.explain-output",
    "terminal.explain-with-ai",
    // The notes of the person about its changes (L37).
    "agent.tell",
    "git.send-notes-to-the-agent",
    // The same about an edit in the file, and the answers of the person to it (L34).
    "agent.edit-here",
    "agent.edit-here-as",
    "agent.accept-edit",
    "agent.discard-edit",
    "agent.ask-for-the-edit-again",
    "agent.stop-edit",
    // Start a program, and put settings with the path of this one on the clipboard (L39).
    "agent.start-an-agent",
    "agent.start-other",
    "app.copy-mcp-settings",
    // Gives the changes to the agent of the person (L36).
    "git.write-commit-message",
    // Bring a program that another plugin ran to the front and write to it (L10).
    "terminal.show-run",
    "terminal.type-into-run",
    // Start a program that the caller names, and `ssh` with the keys of the person (U55, docs/decisions/0190).
    "terminal.new-shell-session",
    "terminal.new-ssh-session",
    // Shows the question whose answer downloads the compiler of Rust and installs it on the computer (AG-13,
    // docs/decisions/0127).
    "app.download-rust-compiler",
    // Puts a program into a directory where the shell of the person looks for them (U20, docs/decisions/0190).
    "app.create-launcher",
    // Begins the port of a plugin to Rust and starts Claude Code with its task: the button of the window Plugins and
    // the command of the application it runs (AG-12, docs/decisions/0130).
    "plugins.port",
    "app.port-plugin",
    // Turns the version in Rust of a plugin on, as `plugins.port-activate` does, by a person: the button of the window
    // Plugins and the command of the application it runs (AG-15, docs/decisions/0133).
    "plugins.turn-on-rust",
    "app.port-activate-plugin",
    // Move and delete the files of the project, and the commands of the window Project that do (UI-23, decision 39 of
    // docs/plans/stage-6a.md, docs/decisions/0147): a file of the project that goes or moves is the person's to decide.
    "editor.move-file",
    "editor.rename-symbol",
    "editor.rename-file",
    "editor.move",
    "editor.do-refactor",
    "editor.cancel-refactoring",
    "editor.delete-file",
    "editor.safe-delete",
    // The same from a row of Structure (N37).
    "navigation.structure-safe-delete",
    "editor.safe-delete-file",
    "editor.delete-symbol",
    "editor.change-export",
    "editor.change-parameters",
    "editor.change-function",
    "editor.extract-class-interface",
    "editor.move-declarations",
    // The same for the scratch files of the person (docs/decisions/0193).
    "scratches.rename-as",
    "scratches.move-as",
    "scratches.delete",
    "file-templates.delete",
    // Write over files, delete them, and take away what they were: the person decides (U18, docs/decisions/0193).
    "local-history.revert",
    "local-history.undo-change",
    "local-history.undo-turn",
    "local-history.do-revert",
    "local-history.clear",
    "local-history.do-clear",
    "project-tree.cut",
    "project-tree.paste",
    "project-tree.paste-as",
    "editor.paste-files",
    "editor.paste-file-as",
    "project-tree.rename",
    "project-tree.move",
    "project-tree.delete",
    "project-tree.safe-delete",
    // Start another application of the computer, and let the files be written that the person or a tool closed (E49, E57,
    // docs/decisions/0177).
    "editor.open-in-external-editor",
    "editor.toggle-read-only",
    // The same for Open In (U35, docs/decisions/0189).
    "editor.open-in-finder",
    "editor.open-in-associated-application",
    "editor.open-in-browser",
    "editor.open-on-hosting",
    // A request goes to a server with what the person has in their files (R27, docs/decisions/0205).
    "editor.http-send",
    "editor.http-send-all",
    // The instructions of a Dockerfile run on the computer (R31, docs/decisions/0205).
    "docker.build-image",
    // The containers of the person (R30).
    "docker.compose-up",
    "docker.start",
    "docker.stop",
    "docker.restart",
    "docker.open-terminal",
    "docker.delete",
    "docker.delete-now",
    // Runs the package manager of the project, and with it the scripts of the packages (R26, docs/decisions/0202).
    "packages.install",
    "packages.install-types",
];

/// The settings of the core that say something of the person and not how the program looks and works: their directories,
/// the words they taught the spelling, what they called their own. A third-party plugin reads the other settings of the
/// core and not these (SEC-1, docs/decisions/0216): with the right to one host it would tell them to it.
pub const PERSONAL_SETTINGS: &[&str] = &[
    "app.projects-directory",
    // Which plugins the person gave their files to.
    "editor.files-of-plugins",
    "editor.spelling-dictionaries",
    "editor.spelling-project-words",
    "editor.spelling-words",
    "editor.typescript-answers",
    "ui.abbreviations",
    "ui.background-picture",
    "ui.quick-lists",
];

/// How the ids of the commands of External Tools begin (R32, docs/decisions/0202): each starts a program that the person
/// wrote into a file of theirs, so there is no list of them.
pub const EXTERNAL_TOOL: &str = "external-tools.run-";

/// How the ids of the commands of the quick lists begin (U57, docs/decisions/0192): each opens a list that the person put
/// together, so there is no list of them.
pub const QUICK_LIST: &str = "quick-lists.open-";

/// Whether only a person runs the command: one of [`PERSON_ONLY_COMMANDS`], or a tool of the person.
pub fn is_for_a_person(command: &str) -> bool {
    PERSON_ONLY_COMMANDS.contains(&command) || command.starts_with(EXTERNAL_TOOL)
}

/// `interface.function` and what it needs, in the order of the interfaces of the world. The handlers are not
/// here: the core calls them, a plugin does not.
pub const RULES: [(&str, Need); 75] = [
    ("commands.execute", Need::CommandOfOthers),
    ("settings.get", Need::SettingOfOthers),
    ("tool-windows.refresh", Need::Own),
    ("tool-windows.show", Need::Own),
    ("tool-windows.toggle", Need::Own),
    ("tool-windows.select", Need::Own),
    ("project.root", Need::Nothing),
    ("project.read-directory", Need::ReadFiles),
    ("project.read-times", Need::ReadFiles),
    ("project.absolute-path", Need::ReadFiles),
    ("project.is-trusted", Need::Nothing),
    // The list and the events are about the files that the plugin may read.
    ("documents.open-documents", Need::ReadFiles),
    ("documents.active", Need::ReadFiles),
    ("documents.text", Need::ReadFiles),
    ("documents.read", Need::ReadFiles),
    ("documents.apply", Need::WriteFiles),
    ("documents.save", Need::WriteFiles),
    // A name, not a file.
    ("documents.language-of", Need::Nothing),
    ("diagnostics.publish", Need::Own),
    ("search.add", Need::Own),
    ("status-bar.update", Need::Own),
    ("status-bar.progress", Need::Nothing),
    ("notifications.show", Need::Own),
    ("notifications.hide", Need::Own),
    ("background.start", Need::BuiltInOnly),
    ("background.sleep", Need::Nothing),
    ("background.finish-before-leaving", Need::BuiltInOnly),
    ("background.take-turn", Need::BuiltInOnly),
    ("background.end-turn", Need::BuiltInOnly),
    ("background.want-turn", Need::BuiltInOnly),
    ("processes.start", Need::Process),
    ("processes.write", Need::Own),
    ("processes.close-input", Need::Own),
    ("processes.read", Need::Own),
    ("processes.kill", Need::Own),
    ("processes.finish-before-leaving", Need::Own),
    ("processes.resize", Need::Own),
    ("processes.foreground", Need::Own),
    ("downloads.fetch", Need::BuiltInOnly),
    ("downloads.find", Need::BuiltInOnly),
    ("native-views.open", Need::BuiltInOnly),
    ("native-views.close", Need::BuiltInOnly),
    ("vcs.set-statuses", Need::BuiltInOnly),
    ("vcs.bases-changed", Need::BuiltInOnly),
    ("vcs.watch", Need::BuiltInOnly),
    ("pick-lists.show", Need::Own),
    ("dialogs.ask-text", Need::Own),
    ("dialogs.confirm", Need::Own),
    ("terminals.run", Need::Process),
    ("terminals.wait", Need::Own),
    ("terminals.stop", Need::Own),
    // For the provider of the terminal.
    ("terminals.ended", Need::BuiltInOnly),
    ("system.open-url", Need::Network),
    ("storage.get", Need::Own),
    ("storage.keys", Need::Own),
    ("storage.set", Need::Own),
    ("storage.flush", Need::Own),
    ("clipboard.read-text", Need::ReadClipboard),
    ("clipboard.write-text", Need::WriteClipboard),
    ("secrets.get", Need::Secrets),
    ("secrets.set", Need::Secrets),
    ("secrets.delete", Need::Secrets),
    ("leaving.mark", Need::Own),
    ("decorations.set", Need::Own),
    // The window Plugins and the API of control: what a person does to plugins, not a plugin
    // (docs/decisions/0081).
    ("plugins.all", Need::BuiltInOnly),
    ("plugins.console", Need::BuiltInOnly),
    ("plugins.changed", Need::BuiltInOnly),
    ("plugins.reload", Need::BuiltInOnly),
    ("plugins.set-enabled", Need::BuiltInOnly),
    ("plugins.freeze", Need::BuiltInOnly),
    ("plugins.unfreeze", Need::BuiltInOnly),
    ("plugins.show-folder", Need::BuiltInOnly),
    ("plugins.start-recording", Need::BuiltInOnly),
    ("plugins.stop-recording", Need::BuiltInOnly),
    ("plugins.agent-session", Need::BuiltInOnly),
];

/// What a function needs, by `interface.function`; absent for a function that is not one of the world.
pub fn need_of(function: &str) -> Option<Need> {
    let rule = RULES.iter().find(|(name, _)| *name == function);
    rule.map(|(_, need)| *need)
}

#[cfg(test)]
mod tests;
