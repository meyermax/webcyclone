//! ShellCheck and shfmt of the computer (L25, docs/decisions/0208): they are asked about a text on their input, with a time to
//! answer, and go when nobody waits for them. Nothing is downloaded.

use std::{sync::Arc, time::Duration};

use rust_i18n::t;
use webcyclone_core::{
    Runtime,
    api::{
        Host,
        errors::ApiError,
        processes::{ProcessCommand, ProcessOutput, Processes},
        values::Value,
    },
};

/// The contribution of their processes.
pub const PROCESS: &str = "shell.program";
const PATIENCE: Duration = Duration::from_secs(20);
/// More of an answer is not kept.
const MOST: usize = 32 * 1024 * 1024;
/// Where Homebrew puts them on macOS: a program that was started from the Dock has not the `PATH` of the shell.
const KNOWN: [&str; 2] = ["/opt/homebrew/bin/", "/usr/local/bin/"];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Program {
    ShellCheck,
    Shfmt,
}

impl Program {
    /// The setting with its path.
    pub const fn setting(self) -> &'static str {
        match self {
            Self::ShellCheck => "shell.shellcheck-path",
            Self::Shfmt => "shell.shfmt-path",
        }
    }

    const fn name(self) -> &'static str {
        match self {
            Self::ShellCheck => "shellcheck",
            Self::Shfmt => "shfmt",
        }
    }

    /// The program as the person names it, or as it is found. Reads the disk: not on the thread that draws (AR-4).
    fn path(self, host: &Host) -> String {
        match host.settings.get(self.setting().into()) {
            Ok(Value::Text(path)) if !path.trim().is_empty() => path.trim().to_owned(),
            _ => {
                // The tests never find the programs of the computer.
                let is_a_test = cfg!(any(test, feature = "testing"));
                let known = KNOWN.iter().filter(|_| !is_a_test);
                let mut known = known.map(|directory| format!("{directory}{}", self.name()));
                let found = known.find(|path| std::path::Path::new(path).is_file());
                found.unwrap_or_else(|| self.name().to_owned())
            }
        }
    }
}

/// Why there is no answer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Wrong {
    /// The program is not on the computer.
    Missing,
    /// The person does not trust the project: nothing runs in it.
    Untrusted,
    /// What it says for the person.
    Failed(String),
}

impl From<ApiError> for Wrong {
    fn from(error: ApiError) -> Self {
        match error.code.as_str() {
            "processes.cannot-start" => Self::Missing,
            "processes.untrusted" => Self::Untrusted,
            _ => Self::Failed(error.message),
        }
    }
}

/// Ends a process that nobody waits for any more.
struct Running {
    processes: Arc<dyn Processes>,
    number: Option<u32>,
}

impl Drop for Running {
    fn drop(&mut self) {
        if let Some(number) = self.number {
            let _ = self.processes.kill(number);
        }
    }
}

/// What a program was started with.
pub struct Asked<'a> {
    pub arguments: Vec<String>,
    /// Where it runs: the directory of the script, whose settings and whose neighbours it reads.
    pub directory: Option<String>,
    pub input: &'a str,
}

/// Runs a program to its end: its code and what it wrote.
pub async fn ask(
    host: &Host,
    runtime: &Arc<dyn Runtime>,
    program: Program,
    asked: Asked<'_>,
) -> Result<(Option<i32>, String, String), Wrong> {
    let command = ProcessCommand {
        directory: asked.directory,
        ..ProcessCommand::new(program.path(host), asked.arguments)
    };
    let answer = to_the_end(host, command, asked.input);
    let late = async {
        runtime.timer(PATIENCE).await;
        let seconds = PATIENCE.as_secs();
        let said = t!(
            "editor.shell.no_answer",
            name = program.name(),
            count = seconds
        );
        Err(Wrong::Failed(said.into_owned()))
    };
    futures_lite::future::or(answer, late).await
}

async fn to_the_end(
    host: &Host,
    command: ProcessCommand,
    input: &str,
) -> Result<(Option<i32>, String, String), Wrong> {
    let processes = &host.processes;
    let number = processes.start(PROCESS.into(), command).await?;
    let mut running = Running {
        processes: processes.clone(),
        number: Some(number),
    };
    processes.write(number, input.as_bytes().to_vec())?;
    // It may be at its end already.
    let _ = processes.close_input(number);
    let (mut output, mut said) = (Vec::new(), Vec::new());
    let code = loop {
        match processes.read(number).await? {
            ProcessOutput::Standard(bytes) if output.len() < MOST => output.extend(bytes),
            ProcessOutput::Error(bytes) if said.len() < MOST => said.extend(bytes),
            ProcessOutput::Standard(_) | ProcessOutput::Error(_) => {}
            ProcessOutput::Exited(code) => break code,
        }
    };
    running.number = None;
    let text = |bytes: Vec<u8>| String::from_utf8_lossy(&bytes).into_owned();
    Ok((code, text(output), text(said)))
}
