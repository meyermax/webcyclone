//! `plugins.agent-session` of the contract (AG-18, docs/decisions/0112): the command that starts Claude Code for the
//! project with the folder of a plugin of its session, which the built-in plugin `agent` runs in a tab of the
//! terminal. The application knows what the folder and the command are made of — its data directory, this binary, the
//! project, the pages of this build — and the plugin knows only the contract (AR-3); the folder and the command line
//! are `webcyclone_control_api::claude_session`, the texts of the refusals too (QA-4).
//!
//! Nothing is written while the agent could not act: in `--safe-mode`, the control API only reads; while the API of
//! this process does not run — `app.control-api` is off, or it could not start — the agent could not reach it. Whether
//! it runs is asked as `ctl` asks: a connection to the socket of this process.

use std::path::{Path, PathBuf};

use webcyclone_control_api::{Agent, claude_session, other_sessions, socket};
use webcyclone_core::api::{
    errors::ApiError,
    processes::{EnvironmentVariable, ProcessCommand},
};
use webcyclone_ui::State;

use crate::{program, projects};

/// Copies the settings of MCP for an agent that a person starts themself (L39, LG-148).
pub(crate) const COPY_MCP_SETTINGS: &str = "app.copy-mcp-settings";

/// [`COPY_MCP_SETTINGS`] in the window of the project `here`.
pub(crate) fn copy_settings(here: &Path, cx: &State) {
    let Some(project) = projects::project_of(here, cx) else {
        return;
    };
    program::spawn(cx, async move {
        let binary = std::env::current_exe().and_then(|path| path.canonicalize());
        let written = match binary {
            Ok(binary) => {
                let settings = other_sessions::mcp_settings(&binary);
                project.host.clipboard.write_text(settings).await
            }
            Err(error) => Err(claude_session::binary_unknown(&error)),
        };
        if let Err(error) = written {
            project.messages.not_used(vec![error]);
        }
    });
}

/// What the sessions of agents of a process are made of. The tests give their own binary and configuration directory.
#[derive(Clone, Debug, Default)]
pub struct AgentStartup {
    /// The program of `webcyclone` a session runs: `None`, the one of this process (`std::env::current_exe`); the
    /// tests give the binary `webcyclone` of their build.
    pub executable: Option<PathBuf>,
    /// `WEBCYCLONE_CONFIG_DIR` a session gets: `None`, the one of this process, when it has one. The tests give the
    /// directory of their profile, as `ctl` of the tests gets it.
    pub config_dir_variable: Option<PathBuf>,
}

/// The sessions of agents of one project.
#[derive(Clone, Debug)]
pub(crate) struct AgentSessions {
    pub startup: AgentStartup,
    /// `None`: the home of the user is not known, the application has no data directory.
    pub data_dir: Option<PathBuf>,
    pub project: PathBuf,
    pub safe_mode: bool,
}

impl AgentSessions {
    /// Writes the folder of the session for `agent` anew and answers the command that starts `program` with it and
    /// the `arguments` of the person. Connects to the socket and writes the disk: on the thread of the call, never
    /// the one that draws (AR-4). A folder the system refused this process is written again, and the command comes
    /// when it is written (docs/decisions/0114).
    pub async fn start(
        &self,
        agent: &str,
        program: String,
        arguments: &[String],
    ) -> Result<ProcessCommand, ApiError> {
        let agent = Agent::new(agent)?;
        if self.safe_mode {
            return Err(claude_session::safe_mode());
        }
        let Some(data_dir) = &self.data_dir else {
            return Err(claude_session::no_data_directory());
        };
        if !runs(data_dir) {
            return Err(claude_session::control_api_off());
        }
        let executable = match &self.startup.executable {
            Some(executable) => executable.clone(),
            None => std::env::current_exe()
                .and_then(|path| path.canonicalize())
                .map_err(|error| claude_session::binary_unknown(&error))?,
        };
        let variable = match &self.startup.config_dir_variable {
            Some(directory) => Some(directory.clone()),
            None => std::env::var_os(webcyclone_core::CONFIG_DIR_VARIABLE)
                .filter(|value| !value.is_empty())
                .map(PathBuf::from),
        };
        let session = claude_session::Session {
            data_dir,
            project: &self.project,
            agent: agent.name(),
            executable: &executable,
            config_dir_variable: variable.as_deref(),
            version: env!("CARGO_PKG_VERSION"),
        };
        let path = std::env::var_os("PATH");
        let launch = claude_session::start(&session, arguments, path.as_deref()).await?;
        Ok(ProcessCommand {
            program,
            arguments: launch.arguments,
            // The root of the project (`processes.wit`).
            directory: None,
            environment: launch
                .environment
                .into_iter()
                .map(|(name, value)| EnvironmentVariable::set(name, value))
                .collect(),
            argv0: None,
            terminal: None,
        })
    }
}

/// Whether the server of the control API of this process listens: its socket, as `ctl` finds it, answers.
fn runs(data_dir: &Path) -> bool {
    let pid = std::process::id();
    socket::candidates(data_dir)
        .into_iter()
        .find(|candidate| candidate.pid == pid)
        .is_some_and(|candidate| socket::is_alive(&candidate.socket))
}
