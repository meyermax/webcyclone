//! The program `docker` of the person: Docker Desktop, Colima, OrbStack and the others have the same one, and it knows by
//! itself which of them runs. It is asked with a time to answer, and goes when nobody waits for it.

use std::{sync::Arc, time::Duration};

use webcyclone_core::{
    Runtime,
    api::{
        Host,
        processes::{ProcessCommand, ProcessOutput, Processes},
        values::Value,
    },
};

/// The contribution of its processes.
pub const PROCESS: &str = "docker.program";
/// The setting: a path or a name.
pub const PATH: &str = "docker.path";
const NAME: &str = "docker";

/// So long the program may think about a question.
const PATIENCE: Duration = Duration::from_secs(20);
/// More of an answer is not kept.
const MOST: usize = 8 * 1024 * 1024;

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

/// Where Docker Desktop and Homebrew put it on macOS: a program that was started from the Dock has not the `PATH` of the
/// shell.
const KNOWN: [&str; 3] = [
    "/usr/local/bin/docker",
    "/opt/homebrew/bin/docker",
    "/Applications/Docker.app/Contents/Resources/bin/docker",
];

/// The program as the person names it, or as it is found. Reads the disk: not on the thread that draws (AR-4).
pub fn program(host: &Host) -> String {
    match host.settings.get(PATH.into()) {
        Ok(Value::Text(path)) if !path.trim().is_empty() => path.trim().to_owned(),
        _ => {
            // The tests never find the Docker of the computer.
            let is_a_test = cfg!(any(test, feature = "testing"));
            let mut known = KNOWN.iter().filter(|_| !is_a_test);
            let found = known.find(|path| std::path::Path::new(path).is_file());
            found.map_or(NAME, |path| *path).to_owned()
        }
    }
}

/// Runs `docker` to its end. What it writes, or for the person why there is no answer.
pub async fn ask(
    host: &Host,
    runtime: &Arc<dyn Runtime>,
    arguments: &[&str],
) -> Result<String, String> {
    let command = ProcessCommand::new(program(host), arguments.iter().copied());
    let answer = async { to_the_end(host, command).await };
    let late = async {
        runtime.timer(PATIENCE).await;
        let seconds = PATIENCE.as_secs();
        Err(rust_i18n::t!("editor.docker.no_answer", count = seconds).into_owned())
    };
    futures_lite::future::or(answer, late).await
}

async fn to_the_end(host: &Host, command: ProcessCommand) -> Result<String, String> {
    let processes = &host.processes;
    let started = processes.start(PROCESS.into(), command).await;
    let number = started.map_err(|error| error.message)?;
    let mut running = Running {
        processes: processes.clone(),
        number: Some(number),
    };
    let _ = processes.close_input(number);
    let (mut output, mut said) = (Vec::new(), Vec::new());
    let code = loop {
        match processes
            .read(number)
            .await
            .map_err(|error| error.message)?
        {
            ProcessOutput::Standard(bytes) if output.len() < MOST => output.extend(bytes),
            ProcessOutput::Error(bytes) if said.len() < MOST => said.extend(bytes),
            ProcessOutput::Standard(_) | ProcessOutput::Error(_) => {}
            ProcessOutput::Exited(code) => break code,
        }
    };
    running.number = None;
    if code == Some(0) {
        return Ok(String::from_utf8_lossy(&output).into_owned());
    }
    let said = String::from_utf8_lossy(&said);
    let said = said.split_whitespace().collect::<Vec<_>>().join(" ");
    Err(match said.is_empty() {
        true => rust_i18n::t!("editor.docker.failed").into_owned(),
        false => said,
    })
}
