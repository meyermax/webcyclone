//! The tabs with another shell than the one of the settings and with `ssh` (U55, UI-149, docs/decisions/0190): what
//! [`crate::sessions`] offers, started.

use webcyclone_plugin_api::{
    processes::{ProcessCommand, TerminalSize},
    texts::Message,
};

use super::{Tab, Terminal, texts};
use crate::{
    NEW_SESSION,
    sessions::{Runs, name_of, ssh_arguments},
    settings::Settings,
    shell,
};

/// The program that connects to a server: the one of the system, found as the shell of the user finds it.
const SSH: &str = "ssh";
/// What `ssh` exits with when the connection failed, and the shell when there is no such program.
const NOT_CONNECTED: [i32; 2] = [255, 127];

impl Terminal {
    /// The arrow beside `+`: the list of what a new tab may run.
    pub(super) fn choose_a_session(&mut self) {
        if let Some(window) = &self.window {
            window.run(NEW_SESSION);
        }
    }

    pub(super) fn new_session(&mut self, runs: Runs) {
        let id = self.start_session_of(runs, None);
        self.in_a_new_tab(id);
    }

    /// A terminal that is in no tab yet: its id. Without `directory` it starts where a new tab does.
    pub(super) fn start_session_of(&mut self, runs: Runs, directory: Option<String>) -> usize {
        let name = match &runs {
            Runs::Shell => self.shell_name(),
            Runs::ShellAt(path) => name_of(path).to_owned(),
            Runs::Server(server) => server.clone(),
        };
        let mut command = self.command_of(&runs, self.size.terminal());
        command.directory = directory.or(command.directory);
        let id = self.start(name, command, None);
        if let Some(index) = self.index_of(id) {
            self.tabs[index].runs = runs;
        }
        id
    }

    pub(super) fn command_of(&self, runs: &Runs, size: TerminalSize) -> ProcessCommand {
        let settings = self.shared.settings();
        match runs {
            Runs::Shell => shell::command(&settings, size),
            // The arguments of the settings are of the shell of the settings.
            Runs::ShellAt(path) => {
                let settings = Settings {
                    shell_path: Some(path.clone()),
                    shell_arguments: Vec::new(),
                    ..settings
                };
                shell::command(&settings, size)
            }
            Runs::Server(server) => {
                let command = ProcessCommand {
                    environment: settings.environment,
                    ..ProcessCommand::new(SSH, ssh_arguments(server))
                };
                self.command_by_the_shell(command, size)
            }
        }
    }

    /// A program by its name through the shell of the user, which says when it is not there ([`shell::run_command`]).
    pub(super) fn command_by_the_shell(
        &self,
        command: ProcessCommand,
        size: TerminalSize,
    ) -> ProcessCommand {
        let settings = self.shared.settings();
        let not_found = Message::new("tab.not_found")
            .with("program", command.program.clone())
            .with("shell", shell::program(&settings));
        shell::run_command(&settings, command, size, &texts::message(&not_found))
    }
}

impl Tab {
    pub(super) fn is_to_a_server(&self) -> bool {
        matches!(self.runs, Runs::Server(_))
    }

    /// What closing the tab ends at any time: the run of another plugin, a connection. A shell that waits for a command is
    /// nothing to ask about.
    pub(super) fn always_runs(&self) -> Option<String> {
        match (&self.run, &self.runs) {
            (Some(_), _) => Some(self.name.clone()),
            (None, Runs::Server(server)) => Some(format!("{SSH} {server}")),
            (None, _) => None,
        }
    }

    /// Whether `ssh` ended without a connection: what it said is to be read, so the tab does not close by itself.
    pub(super) fn has_failed_to_connect(&self, code: Option<i32>) -> bool {
        self.is_to_a_server() && code.is_some_and(|code| NOT_CONNECTED.contains(&code))
    }

    /// Why nothing runs in it yet.
    pub(super) fn waiting_text(&self) -> String {
        match &self.runs {
            Runs::Server(server) => {
                let message = Message::new("tab.waiting_server").with("server", server.clone());
                texts::message(&message)
            }
            _ => texts::text("tab.waiting"),
        }
    }
}
