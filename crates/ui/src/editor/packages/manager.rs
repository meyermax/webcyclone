//! The package manager of the project, run to ask it something (N29, R26, docs/decisions/0186, 0202): a program of the person
//! with the settings the project has for its registries, that is not shown and changes nothing. Whether it may be asked — the
//! trust of the project, the setting — is for the one who asks.

use std::{path::Path, time::Duration};

use webcyclone_core::{
    Runtime, SystemProcesses,
    api::processes::{EnvironmentVariable, ProcessCommand, ProcessOutput, Processes as _},
};

/// The contribution of the process.
pub(in crate::editor) const PROCESS: &str = "editor.package-manager";

/// More of its answer is not read.
const MOST: usize = 8 * 1024 * 1024;

/// A command of a package manager.
pub(in crate::editor) struct Asked<'a> {
    pub program: &'static str,
    pub arguments: Vec<String>,
    /// `None`: the root of the project.
    pub directory: Option<&'a Path>,
    /// A person waits for the answer: one that needs a second try is none.
    pub is_waited_for: bool,
    pub longest: Duration,
}

/// Why there is no answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::editor) enum Failed {
    /// The program is not there, or may not run.
    ToStart,
    /// It took longer than it had, or was ended.
    ToAnswer,
}

/// What it wrote, and the code it ended with. A question that is dropped ends the program too.
pub(in crate::editor) async fn answer(
    processes: &SystemProcesses,
    runtime: &dyn Runtime,
    asked: Asked<'_>,
) -> Result<(String, Option<i32>), Failed> {
    // A program that was started from the Dock has not the `PATH` of the shell, where the package managers are.
    let path = processes.user_path().get().await;
    let mut environment = vec![
        ("PATH", path.path.as_str()),
        // Corepack stands for pnpm and Yarn: it is not to bring one that the person has not.
        ("COREPACK_ENABLE_NETWORK", "0"),
        ("COREPACK_ENABLE_DOWNLOAD_PROMPT", "0"),
        // It is asked one thing, not whether there is a newer one of itself.
        ("NO_UPDATE_NOTIFIER", "1"),
        ("npm_config_update_notifier", "false"),
    ];
    if asked.is_waited_for {
        environment.push(("npm_config_fetch_retries", "0"));
    }
    let environment = environment.into_iter();
    let command = ProcessCommand {
        directory: asked
            .directory
            .map(|directory| directory.to_string_lossy().into_owned()),
        environment: environment
            .map(|(name, value)| EnvironmentVariable::set(name, value))
            .collect(),
        ..ProcessCommand::new(asked.program, asked.arguments)
    };
    let started = processes.start(PROCESS.into(), command).await;
    let running = Running {
        processes,
        number: started.map_err(|_| Failed::ToStart)?,
    };
    let _ = processes.close_input(running.number);
    let ended = async {
        let mut output = Vec::new();
        loop {
            let read = processes.read(running.number).await;
            match read.map_err(|_| Failed::ToAnswer)? {
                ProcessOutput::Standard(bytes) if output.len() < MOST => output.extend(bytes),
                ProcessOutput::Standard(_) | ProcessOutput::Error(_) => {}
                ProcessOutput::Exited(code) => {
                    return Ok((String::from_utf8_lossy(&output).into_owned(), code));
                }
            }
        }
    };
    let late = async {
        runtime.timer(asked.longest).await;
        Err(Failed::ToAnswer)
    };
    futures_lite::future::or(ended, late).await
}

/// Ends the program when nobody waits for it any more; one that has ended does not mind.
struct Running<'a> {
    processes: &'a SystemProcesses,
    number: u32,
}

impl Drop for Running<'_> {
    fn drop(&mut self) {
        let _ = self.processes.kill(self.number);
    }
}
