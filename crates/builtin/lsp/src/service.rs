//! ESLint and Prettier of the project in one process of Node.js that stays (L6, L8, docs/decisions/0209): the script
//! [`SCRIPT`] loads them from the package that a file is in, keeps them and answers a line of JSON with a line of JSON.
//! They are programs of the project, so they run only when it is trusted (SEC-2).

use std::{collections::HashMap, future::poll_fn, task::Poll, task::Waker};

use serde_json::Value;
use webcyclone_plugin_api::{
    errors::ApiError,
    processes::{ProcessCommand, ProcessOutput},
    values::Value as SettingValue,
};

use crate::{Lsp, diagnostics::first, prettier::NODE};

const SCRIPT: &str = include_str!("service.cjs");
/// The task that reads the answers, and the process.
pub(crate) const TASK: &str = "lsp.checks";
pub(crate) const PROCESS: &str = "lsp.checks-process";

/// The longest answer: the first one loads everything. In milliseconds.
const LONGEST: u32 = 60 * 1_000;
/// Nobody asked anything for so long: the process gives its memory back.
const IDLE: u32 = 10 * 60 * 1_000;
/// Bytes of an answer.
const MOST_OUTPUT: usize = 64 * 1_024 * 1_024;
/// Bytes of the error output that a failure tells.
const LONGEST_REASON: usize = 600;

#[derive(Default)]
pub(crate) struct Service {
    process: Option<u32>,
    /// The task reads, or is about to.
    is_running: bool,
    last: u64,
    waiting: HashMap<u64, Waiting>,
    /// The questions that the process has not got yet.
    outgoing: Vec<String>,
}

#[derive(Default)]
struct Waiting {
    answer: Option<Result<Value, ApiError>>,
    waker: Option<Waker>,
}

/// The end of the process, also when the task is dropped: whoever waits for an answer hears of it.
struct Running<'a> {
    lsp: &'a Lsp,
    process: Option<u32>,
    why: ApiError,
}

impl Drop for Running<'_> {
    fn drop(&mut self) {
        if let Some(process) = self.process.take() {
            let _ = self.lsp.host.processes.kill(process);
        }
        let service = &mut self.lsp.state().service;
        service.process = None;
        service.is_running = false;
        service.outgoing.clear();
        for waiting in service.waiting.values_mut() {
            waiting.give(Err(self.why.clone()));
        }
    }
}

impl Waiting {
    fn give(&mut self, answer: Result<Value, ApiError>) {
        self.answer.get_or_insert(answer);
        if let Some(waker) = self.waker.take() {
            waker.wake();
        }
    }
}

/// Takes the question back when nobody waits for its answer any more.
struct Question<'a> {
    lsp: &'a Lsp,
    id: u64,
}

impl Drop for Question<'_> {
    fn drop(&mut self) {
        self.lsp.state().service.waiting.remove(&self.id);
    }
}

impl Lsp {
    /// Asks the service; the answer is what the script says, also when it is `error`. An error here: there is no Node.js,
    /// the project is not trusted, or the process ended.
    pub(crate) async fn ask_the_service(&self, mut question: Value) -> Result<Value, ApiError> {
        if !self.host.project.is_trusted() {
            return Err(failed(
                "the project is not trusted, and its checks are programs of the project",
                "a trusted project",
            ));
        }
        question["root"] = self.host.project.root().await.into();
        let (question, starts) = {
            let service = &mut self.state().service;
            service.last += 1;
            let id = service.last;
            question["id"] = id.into();
            service.outgoing.push(format!("{question}\n"));
            service.waiting.insert(id, Waiting::default());
            let starts = !std::mem::replace(&mut service.is_running, true);
            (Question { lsp: self, id }, starts)
        };
        if starts && let Err(error) = self.host.background.start(TASK.into()) {
            self.state().service.is_running = false;
            return Err(error);
        }
        self.send_the_questions();
        let id = question.id;
        let answer = poll_fn(|cx| {
            let mut state = self.state();
            let Some(waiting) = state.service.waiting.get_mut(&id) else {
                return Poll::Ready(Err(failed("the question was taken back", "an answer")));
            };
            match waiting.answer.take() {
                Some(answer) => Poll::Ready(answer),
                None => {
                    waiting.waker = Some(cx.waker().clone());
                    Poll::Pending
                }
            }
        });
        let limit = async { self.host.background.sleep(LONGEST).await };
        match first(answer, limit).await {
            Some(answer) => answer,
            None => {
                self.restart_the_service();
                let seconds = LONGEST / 1_000;
                Err(failed(
                    format!("there was no answer within {seconds} seconds"),
                    "an answer in time",
                ))
            }
        }
    }

    /// A path of the project, or one that a person wrote, from the root of the disk.
    pub(crate) async fn absolute(&self, path: &str) -> String {
        match path.starts_with('/') {
            true => path.to_owned(),
            false => format!("{}/{path}", self.host.project.root().await),
        }
    }

    /// The folder of the package `name` for a file: the one that the setting `own` says, if there is one, or the one of the nearest
    /// `node_modules` of the project. Nothing runs to find it: most projects have none of these packages.
    pub(crate) async fn package(
        &self,
        name: &str,
        path: &str,
        own: Option<&str>,
    ) -> Option<String> {
        if let Some(named) = own.and_then(|own| self.text_setting(own)) {
            return Some(self.absolute(&named).await);
        }
        if path.starts_with('/') {
            return None; // a file of another project
        }
        let mut directory = path;
        loop {
            directory = directory.rsplit_once('/').map_or("", |(above, _)| above);
            let slash = if directory.is_empty() { "" } else { "/" };
            let found = format!("{directory}{slash}node_modules/{name}");
            let package = format!("{found}/package.json");
            if self.host.documents.read(package).await.is_ok() {
                return Some(self.absolute(&found).await);
            }
            if directory.is_empty() {
                return None;
            }
        }
    }

    /// Gives the process what was asked meanwhile; without a process it waits.
    fn send_the_questions(&self) {
        let (process, questions) = {
            let service = &mut self.state().service;
            let Some(process) = service.process else {
                return;
            };
            (process, std::mem::take(&mut service.outgoing))
        };
        for question in questions {
            // The process has ended: its reader tells everybody.
            let _ = self.host.processes.write(process, question.into_bytes());
        }
    }

    /// The configuration or the package is another one: the next question starts another process. Nothing of a module that
    /// was loaded can be loaded anew.
    pub(crate) fn restart_the_service(&self) {
        let process = self.state().service.process;
        if let Some(process) = process {
            let _ = self.host.processes.kill(process);
        }
    }

    pub(crate) fn node(&self) -> String {
        match self.host.settings.get(NODE.into()) {
            Ok(SettingValue::Text(node)) if !node.trim().is_empty() => node,
            _ => "node".to_owned(),
        }
    }

    /// The task [`TASK`]: one life of the process.
    pub(crate) async fn run_the_service(&self) -> Result<(), ApiError> {
        let processes = &self.host.processes;
        let mut running = Running {
            lsp: self,
            process: None,
            why: failed("the checks were stopped", "a process that runs"),
        };
        let command = ProcessCommand::new(self.node(), ["-e", SCRIPT]);
        let process = match processes.start(PROCESS.into(), command).await {
            Ok(process) => process,
            Err(error) => {
                running.why = error;
                return Ok(());
            }
        };
        running.process = Some(process);
        self.state().service.process = Some(process);
        self.send_the_questions();
        let (mut output, mut said) = (Vec::new(), Vec::new());
        loop {
            let idle = async { self.host.background.sleep(IDLE).await };
            let Some(part) = first(processes.read(process), idle).await else {
                let is_idle = self.state().service.waiting.is_empty();
                match is_idle {
                    true => return Ok(()),
                    false => continue,
                }
            };
            match part? {
                ProcessOutput::Standard(bytes) => {
                    output.extend(bytes);
                    self.take_the_answers(&mut output);
                    if output.len() > MOST_OUTPUT {
                        running.why = failed("an answer is too long", "fewer problems in a file");
                        return Ok(());
                    }
                }
                ProcessOutput::Error(bytes) => {
                    said.extend(bytes);
                    let too_many = said.len().saturating_sub(LONGEST_REASON);
                    said.drain(..too_many);
                }
                ProcessOutput::Exited(_) => {
                    running.process = None;
                    let said = String::from_utf8_lossy(&said);
                    let said = said.split_whitespace().collect::<Vec<_>>().join(" ");
                    running.why =
                        failed(format!("Node.js ended: {said}"), "a process that goes on");
                    return Ok(());
                }
            }
        }
    }

    /// The whole lines are answers; the rest waits for its end.
    fn take_the_answers(&self, output: &mut Vec<u8>) {
        while let Some(end) = output.iter().position(|byte| *byte == b'\n') {
            let line: Vec<u8> = output.drain(..=end).collect();
            let Ok(answer) = serde_json::from_slice::<Value>(&line) else {
                continue;
            };
            let id = answer["id"].as_u64().unwrap_or_default();
            if let Some(waiting) = self.state().service.waiting.get_mut(&id) {
                waiting.give(Ok(answer));
            }
        }
    }
}

fn failed(why: impl Into<String>, expected: &str) -> ApiError {
    ApiError {
        code: "lsp.checks-failed".into(),
        place: "plugin lsp, ESLint and Prettier of the project".into(),
        message: why.into(),
        expected: expected.into(),
        fix: "do what the message names; `lsp.node` names the program node".into(),
        source: None,
    }
}
