//! The message of a commit written by Claude Code of the person (L36, LG-127, GT-45, docs/decisions/0212): the button beside
//! Amend gives it the chosen changes, and what it answers stands in the field, to be read and changed before the commit.
//!
//! The program of the setting of the plugin `agent` runs once, without tools, without the settings and the hooks of the
//! person, and keeps no session. It gets the changes by its input, never by its arguments, which other programs see.
//! Files with passwords and keys are named in it and not shown. A second press stops it.

use std::sync::{Mutex, PoisonError};

use webcyclone_plugin_api::{
    background::BackgroundTask,
    commands::Command,
    diagnostics::Severity,
    errors::ApiError,
    manifest::Contribution,
    notifications::Notification,
    processes::{Process, ProcessCommand, ProcessOutput},
    secret_files::is_secret,
    settings::Setting,
    values::{Value, ValueKind},
};

use super::{Change, Kind, Planned};
use crate::{
    Git,
    failure::{Failure, Reason},
    operations::Told,
    run::{Access, GitRun},
};

/// Writes the message, or stops what writes it.
pub const WRITE_MESSAGE: &str = "git.write-commit-message";
/// The task that waits for the program.
pub const TASK: &str = "git.write-commit-message-task";
/// What the person asks for besides the message, such as its language.
pub const REQUEST: &str = "git.commit-message-request";
const PROCESS: &str = "git.agent";
/// The setting of the plugin `agent` with the program of Claude Code, and the program without it.
const PROGRAM: &str = "agent.claude-path";
const CLAUDE: &str = "claude";
const NOT_WRITTEN: &str = "git.message-not-written";
const SAID_NOTHING: &str = "git.message-said-nothing";
const UNTRUSTED: &str = "git.message-untrusted";

/// The most of the changes that are given, in bytes: what is over is cut at a line, and said.
const MOST: usize = 120 * 1024;
/// The last messages of the branch are the example of the style.
const EXAMPLES: &str = "--max-count=8";
/// More than a message is no message.
const LONGEST: usize = 16 * 1024;

/// Finds the program as the terminal of the person does, and runs it.
const RUN: &str = r#"found=$("${SHELL:-/bin/sh}" -lc 'printf "@@%s@@" "$PATH"' </dev/null 2>/dev/null | sed -n 's/.*@@\(.*\)@@.*/\1/p')
PATH=${found:-$PATH}:$HOME/.local/bin:/opt/homebrew/bin:/usr/local/bin
export PATH
exec "$@""#;

const WORDS: &str = "Write the message of a git commit for the changes on the standard input. Answer with the message only: no \
quotes, no code fence, no explanation. The first line says what changes, in at most 72 characters; a body only when the \
reason is not plain from the changes. Follow the language and the style of the recent messages, which come first.";

/// The names of the files are arguments of git: the ones over this, in bytes, are named and not shown.
const MOST_NAMES: usize = 64 * 1024;

/// What the agent is told of the words that stand in the field.
const BEGUN: &str = "The person began the message so, keep what it begins with";
const AMENDED: &str = "The changes go into the last commit, write the message for both. It has now";

/// Why there is no message.
enum Why {
    /// What the window Commit says beside its buttons, as for a commit.
    Git(Failure),
    /// The words of the program; empty: it said nothing.
    Program(String),
}

impl From<Failure> for Why {
    fn from(failure: Failure) -> Self {
        Self::Git(failure)
    }
}

/// The run that is on its way.
#[derive(Default)]
pub(crate) struct Writing(Mutex<Option<Run>>);

#[derive(Default)]
struct Run {
    process: Option<u32>,
    is_stopped: bool,
}

pub(crate) fn contributions() -> Vec<Contribution> {
    let notification = |id: &str, text: &str| {
        Contribution::from(Notification {
            id: id.into(),
            severity: Severity::Warning,
            text_key: text.into(),
            actions: Vec::new(),
        })
    };
    vec![
        Command {
            id: WRITE_MESSAGE.into(),
            title_key: "commands.write-commit-message".into(),
            condition: None,
            parameters: Vec::new(),
        }
        .into(),
        BackgroundTask {
            id: TASK.into(),
            at_start: false,
        }
        .into(),
        Process { id: PROCESS.into() }.into(),
        Setting {
            key: REQUEST.into(),
            kind: ValueKind::Text,
            default: Value::Text(String::new()),
            description_key: "settings.commit-message-request".into(),
            choices: Vec::new(),
            program: false,
        }
        .into(),
        notification(NOT_WRITTEN, "commit.agent.not-written"),
        notification(SAID_NOTHING, "commit.agent.said-nothing"),
        notification(UNTRUSTED, "commit.agent.untrusted"),
    ]
}

impl Git {
    fn writing(&self) -> std::sync::MutexGuard<'_, Option<Run>> {
        let writing = &self.writing_the_message.0;
        writing.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The command: starts the program, or stops the one that runs.
    pub(crate) fn write_the_message(&self) -> Result<(), ApiError> {
        {
            let mut writing = self.writing();
            if let Some(run) = &mut *writing {
                run.is_stopped = true;
                let process = run.process;
                drop(writing);
                if let Some(process) = process {
                    let _ = self.host.processes.kill(process);
                }
                return Ok(());
            }
            if !self.host.project.is_trusted() {
                drop(writing);
                self.tell(Told::new(UNTRUSTED));
                return Ok(());
            }
            if self.commit.lock().chosen_changes().is_empty() {
                drop(writing);
                self.commit.refused(Failure::new(Reason::NothingChosen, ""));
                return Ok(());
            }
            *writing = Some(Run::default());
        }
        self.commit.set_writing(true);
        self.host.background.start(TASK.into()).inspect_err(|_| {
            *self.writing() = None;
            self.commit.set_writing(false);
        })
    }

    /// The task.
    pub(crate) async fn message_by_an_agent(&self) {
        let (files, before, is_amend) = {
            let state = self.commit.lock();
            (state.planned(), state.message.clone(), state.amend)
        };
        let written = self.asked_for_the_message(&files, &before, is_amend).await;
        let is_stopped = self.writing().take().is_none_or(|run| run.is_stopped);
        self.commit.set_writing(false);
        match written {
            _ if is_stopped => {}
            Ok(message) => self.commit.put_written(&before, message),
            Err(Why::Git(failure)) => self.commit.refused(failure),
            Err(Why::Program(said)) if said.is_empty() => self.tell(Told::new(SAID_NOTHING)),
            Err(Why::Program(said)) => self.tell(Told::new(NOT_WRITTEN).with("reason", said)),
        }
    }

    async fn asked_for_the_message(
        &self,
        files: &[Planned],
        before: &str,
        is_amend: bool,
    ) -> Result<String, Why> {
        let difference = self.changes_for_an_agent(files).await?;
        let recent = self.recent_messages().await?;
        let begun = match is_amend {
            true => AMENDED,
            false => BEGUN,
        };
        let input = input_of(&recent, begun, before, &difference);
        let own = match self.host.settings.get(REQUEST.into()) {
            Ok(Value::Text(own)) => own,
            _ => String::new(),
        };
        let program = match self.host.settings.get(PROGRAM.into()) {
            Ok(Value::Text(program)) if !program.trim().is_empty() => program.trim().to_owned(),
            _ => CLAUDE.to_owned(),
        };
        let command = ProcessCommand::new("/bin/sh", arguments(&program, &own));
        let processes = &self.host.processes;
        let words = |error: ApiError| Why::Program(error.message);
        let process = processes
            .start(PROCESS.into(), command)
            .await
            .map_err(words)?;
        let is_stopped = match &mut *self.writing() {
            Some(run) => {
                run.process = Some(process);
                run.is_stopped
            }
            None => true,
        };
        if is_stopped {
            let _ = processes.kill(process);
            return Err(Why::Program(String::new()));
        }
        // A program that ends before it has read all says why itself.
        let _ = processes.write(process, input.into_bytes());
        let _ = processes.close_input(process);
        let (mut said, mut failed) = (Vec::new(), Vec::new());
        let code = loop {
            match processes.read(process).await.map_err(words)? {
                ProcessOutput::Standard(bytes) => said.extend(bytes),
                ProcessOutput::Error(bytes) => failed.extend(bytes),
                ProcessOutput::Exited(code) => break code,
            }
            if said.len() > LONGEST || failed.len() > LONGEST {
                let _ = processes.kill(process);
                break (said.len() <= LONGEST).then_some(0);
            }
        };
        let message = message_of(&String::from_utf8_lossy(&said));
        match code == Some(0) && !message.is_empty() {
            true => Ok(message),
            false => {
                let failed = String::from_utf8_lossy(&failed).into_owned();
                let why = failed.lines().chain(message.lines());
                let mut why = why.map(str::trim).filter(|line| !line.is_empty());
                Err(Why::Program(why.next().unwrap_or_default().to_owned()))
            }
        }
    }

    /// The last messages of the branch, none before its first commit.
    async fn recent_messages(&self) -> Result<String, Failure> {
        let log = ["log", EXAMPLES, "--no-merges", "--format=%B%n---"];
        let target = self.target().ok_or_else(no_repository)?;
        let said = self.queue().run(&target, GitRun::new(Access::Read, log));
        let said = said.await.map(|output| output.stdout).unwrap_or_default();
        Ok(String::from_utf8_lossy(&said).into_owned())
    }

    /// The chosen changes as a patch: of a file with lines left out the others only. A new file is given as it is.
    async fn changes_for_an_agent(&self, files: &[Planned]) -> Result<String, Failure> {
        let target = self.target().ok_or_else(no_repository)?;
        let (whole, parts) = self.chosen_parts(files).await?;
        let has_commits = self.head_now(&target, "HEAD").await?.is_some();
        let mut said = String::new();
        let mut not_shown: Vec<&Change> = Vec::new();
        let mut new: Vec<&Change> = Vec::new();
        let mut names: Vec<String> = Vec::new();
        for Planned { change, .. } in &whole {
            let length: usize = names.iter().map(String::len).sum();
            if has_secrets(change) || length > MOST_NAMES {
                not_shown.push(change);
            } else if change.kind == Kind::Untracked || !has_commits {
                new.push(change);
            } else {
                names.extend(change.paths());
            }
        }
        if !names.is_empty() {
            let diff = [
                "diff",
                "HEAD",
                "--no-color",
                "--no-ext-diff",
                "--no-textconv",
                "-M",
                "--",
            ];
            let arguments = diff.into_iter().map(str::to_owned).chain(names);
            // A name with a star is a name.
            let run = GitRun {
                environment: vec![("GIT_LITERAL_PATHSPECS".into(), "1".into())],
                ..GitRun::new(Access::Read, arguments)
            };
            let output = self.queue().run(&target, run).await?;
            said = String::from_utf8_lossy(&output.stdout).into_owned();
        }
        for part in &parts {
            match has_secrets(&part.change) {
                true => not_shown.push(&part.change),
                false => said.push_str(&part.chosen().patch()),
            }
        }
        for change in new {
            said.push_str(&format!("\nNew file {}\n", change.path));
            if said.len() > MOST {
                continue;
            }
            // A directory and a picture have no text: their names say enough.
            if let Ok(text) = self.host.documents.read(change.in_project.clone()).await {
                said.push_str(&text);
            }
        }
        for change in not_shown {
            said.push_str(&format!("\nChanged, not shown: {}\n", change.path));
        }
        Ok(said)
    }
}

fn no_repository() -> Failure {
    Failure::new(Reason::Other, "the project is not in a repository")
}

/// The name of the file, or the one it had, says that it has passwords or keys.
fn has_secrets(change: &Change) -> bool {
    change.paths().iter().any(|path| is_secret(path))
}

fn arguments(program: &str, own: &str) -> Vec<String> {
    let request = match own.trim() {
        "" => WORDS.to_owned(),
        own => format!("{WORDS} The person asks besides: {own}"),
    };
    let arguments = [
        "-c",
        RUN,
        "sh",
        program,
        "-p",
        &request,
        "--output-format",
        "text",
        // It writes words and does nothing: without the tools of Claude Code and without the servers of MCP, which the first
        // flag leaves.
        "--tools",
        "",
        "--strict-mcp-config",
        "--setting-sources",
        "",
        "--no-session-persistence",
    ];
    arguments.map(str::to_owned).to_vec()
}

fn input_of(recent: &str, begun: &str, before: &str, difference: &str) -> String {
    let mut input = format!("Recent messages:\n\n{}\n", recent.trim());
    if !before.trim().is_empty() {
        input.push_str(&format!("\n{begun}:\n\n{}\n", before.trim()));
    }
    input.push_str("\nThe changes:\n\n");
    let end = match difference.len() > MOST {
        true => difference[..difference.floor_char_boundary(MOST)]
            .rfind('\n')
            .unwrap_or(0),
        false => difference.len(),
    };
    input.push_str(&difference[..end]);
    if end < difference.len() {
        input.push_str("\n\nThe changes go on, the rest is left out.\n");
    }
    input
}

/// The message without what stands around it all the same: a fence, quotes, spaces.
fn message_of(said: &str) -> String {
    let said = said.trim();
    let inside = said
        .strip_prefix("```")
        .and_then(|said| said.strip_suffix("```"));
    // The first line of a fence may name a language.
    let said = inside.map_or(said, |inside| {
        inside.split_once('\n').map_or(inside, |(_, rest)| rest)
    });
    let lines: Vec<&str> = said.trim().lines().map(str::trim_end).collect();
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn l36_lg127_what_the_agent_is_given() {
        let input = input_of("One\n---\n", BEGUN, "", "diff --git a b\n");
        assert_eq!(
            input,
            "Recent messages:\n\nOne\n---\n\nThe changes:\n\ndiff --git a b\n"
        );
        assert!(input_of("", BEGUN, " Fix ", "").contains("keep what it begins with:\n\nFix\n"));
        let long = "строка\n".repeat(MOST / 6);
        let cut = input_of("", BEGUN, "", &long);
        assert!(cut.len() < MOST + 200 && cut.ends_with("the rest is left out.\n"));
        assert!(!cut.contains("стро\n"), "whole lines");

        let given = arguments("/opt/claude", "in Russian");
        assert_eq!(given[2..5], ["sh", "/opt/claude", "-p"]);
        assert!(given[5].ends_with("The person asks besides: in Russian"));
        let tools = given.iter().position(|one| one == "--tools").unwrap();
        assert_eq!(given[tools + 1..tools + 3], ["", "--strict-mcp-config"]);
        assert!(arguments("claude", " ")[5].ends_with("which come first."));
    }

    #[test]
    fn l36_lg127_the_message_alone() {
        assert_eq!(
            message_of("\nFix the sum \n\nIt was wrong\n"),
            "Fix the sum\n\nIt was wrong"
        );
        assert_eq!(message_of("```text\nFix the sum\n```\n"), "Fix the sum");
        assert_eq!(message_of("```\nFix\n```"), "Fix");
        assert_eq!(message_of(" \n"), "");
    }
}
