//! Edit the Code Here (L34, LG-124, docs/decisions/0212): the person writes what to change over the selected code, or what to
//! write at the caret. Claude Code of the person answers with the new text of that place, once, without tools and without a
//! session; the difference and a question stand in the window, and the file changes when the person accepts it. With other
//! words the same is asked again.
//!
//! The program gets the file by its input, never by its arguments, which other programs see. Of a file with passwords and
//! keys nothing is asked.

use std::ops;

use webcyclone_plugin_api::{
    background::BackgroundTask,
    commands::{Argument, Command, Parameter},
    diagnostics::Severity,
    dialogs::TextPrompt,
    documents::DocumentEdits,
    errors::ApiError,
    manifest::Contribution,
    menus::{Menu, MenuItem},
    notifications::{Notification, NotificationAction},
    positions,
    processes::{Process, ProcessCommand, ProcessOutput},
    secret_files::is_secret,
    status_bar::{Side, Status, StatusItem, StatusLevel},
    text::TextEdit,
    texts::Message,
    values::ValueKind,
};

use crate::{Agent, TEXT, UNTRUSTED, lock};

/// Asks what to do with the selected code, or what to write at the caret.
pub const EDIT_HERE: &str = "agent.edit-here";
/// The answer of the field.
pub const EDIT_AS: &str = "agent.edit-here-as";
const FIELD: &str = "agent.edit-words";
/// What the person does with the proposal.
pub const ACCEPT: &str = "agent.accept-edit";
pub const DISCARD: &str = "agent.discard-edit";
pub const AGAIN: &str = "agent.ask-for-the-edit-again";
pub const STOP: &str = "agent.stop-edit";
/// The question about it.
pub const PROPOSES: &str = "agent.proposes-an-edit";
/// In the status bar while the program works.
pub const WORKS: &str = "agent.edits";
pub(crate) const TASK: &str = "agent.edit";
const PROCESS: &str = "agent.edit-process";

const FAILED: &str = "agent.edit-failed";
const SAID_NOTHING: &str = "agent.edit-said-nothing";
const TOO_LONG: &str = "agent.edit-too-long";
const SECRET: &str = "agent.edit-secret";
const STALE: &str = "agent.edit-stale";

/// The commands of the plugin git and of the editor that show how two texts differ, and a file at a line.
const COMPARE_TEXT: &str = "git.compare-text";
const OPEN_FILE: &str = "editor.open-file";

/// The most of the file that is given, in bytes. The code to change is given whole, or nothing is asked.
const MOST: usize = 120 * 1024;
/// More than that is no answer.
const LONGEST: usize = 512 * 1024;

/// Finds the program as the terminal of the person does, and runs it.
const RUN: &str = r#"found=$("${SHELL:-/bin/sh}" -lc 'printf "@@%s@@" "$PATH"' </dev/null 2>/dev/null | sed -n 's/.*@@\(.*\)@@.*/\1/p')
PATH=${found:-$PATH}:$HOME/.local/bin:/opt/homebrew/bin:/usr/local/bin
export PATH
exec "$@""#;

const FROM: &str = "<<<<<<<< REPLACE FROM HERE";
const TO: &str = ">>>>>>>> TO HERE";
const WORDS: &str = "Change code as the person asks. The standard input has the request, then a file in which one place stands \
between the marks `<<<<<<<< REPLACE FROM HERE` and `>>>>>>>> TO HERE`. Answer with the text that takes the place of what is \
between them, and with nothing else: no marks, no code fence, no explanation, nothing from around the place. When nothing \
is between them, the text is new and goes there. Keep the indentation and the style of the file.";

/// What the person asked, and about which text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Asked {
    path: String,
    /// The text of the file then, and the place in it, in bytes.
    whole: String,
    at: ops::Range<usize>,
    words: String,
    /// What Claude Code proposed for it before.
    refused: Option<String>,
}

impl Asked {
    fn before(&self) -> &str {
        &self.whole[self.at.clone()]
    }

    /// The whole text with another one at the place.
    fn with(&self, text: &str) -> String {
        let (head, tail) = (&self.whole[..self.at.start], &self.whole[self.at.end..]);
        format!("{head}{text}{tail}")
    }

    /// Where the place is in the text of now: what the person wrote meanwhile is over it or under it. `None`: the place
    /// itself is another one, or both changed.
    fn place_in(&self, now: &str) -> Option<ops::Range<usize>> {
        if now.starts_with(&self.whole[..self.at.end]) {
            return Some(self.at.clone());
        }
        let rest = &self.whole[self.at.start..];
        let start = now.strip_suffix(rest)?.len();
        Some(start..start + self.before().len())
    }

    /// What the program reads: of a long file the lines around the place.
    fn input(&self) -> String {
        let room = MOST.saturating_sub(self.before().len()) / 2;
        let (head, tail) = (&self.whole[..self.at.start], &self.whole[self.at.end..]);
        let head = match head.len() > room {
            true => {
                let from = head.ceil_char_boundary(head.len() - room);
                head[from..].split_once('\n').map_or("", |(_, rest)| rest)
            }
            false => head,
        };
        let tail = match tail.len() > room {
            true => {
                let to = tail.floor_char_boundary(room);
                tail[..to].rsplit_once('\n').map_or("", |(rest, _)| rest)
            }
            false => tail,
        };
        let refused = match &self.refused {
            Some(text) => {
                format!("You answered this before, and the person did not take it:\n\n{text}\n\n")
            }
            None => String::new(),
        };
        format!(
            "The request: {}\n\n{refused}The file {}:\n\n{head}{FROM}{}{TO}{tail}",
            self.words,
            self.path,
            self.before(),
        )
    }
}

/// How far the edit is; one at a time.
#[derive(Default)]
pub(crate) struct Editing {
    /// Of the last request: an answer to one before is not wanted.
    number: u64,
    stage: Stage,
}

#[derive(Default)]
enum Stage {
    #[default]
    Nothing,
    /// The field is shown.
    Field(Asked),
    Runs(Asked, Option<u32>),
    Proposed(Asked, String),
}

pub(crate) fn contributions() -> Vec<Contribution> {
    let command = |id: &str, title: &str, condition: Option<&str>, parameters| -> Contribution {
        Command {
            id: id.into(),
            title_key: title.into(),
            condition: condition.map(str::to_owned),
            parameters,
        }
        .into()
    };
    let card = |id: &str, text: &str, actions: Vec<NotificationAction>| {
        Contribution::from(Notification {
            id: id.into(),
            severity: match id {
                PROPOSES => Severity::Information,
                _ => Severity::Warning,
            },
            text_key: text.into(),
            actions,
        })
    };
    let action = |title: &str, command: &str| NotificationAction {
        title_key: title.into(),
        command: command.into(),
    };
    let text = Parameter {
        name: TEXT.into(),
        kind: ValueKind::Text,
        required: false,
    };
    let answers = vec![
        action("edit.accept", ACCEPT),
        action("edit.discard", DISCARD),
        action("edit.again", AGAIN),
    ];
    let again = || vec![action("edit.again", AGAIN)];
    vec![
        command(EDIT_HERE, "commands.edit-here", Some("editor"), Vec::new()),
        command(EDIT_AS, "commands.edit-here-as", None, vec![text]),
        command(ACCEPT, "commands.accept-edit", None, Vec::new()),
        command(DISCARD, "commands.discard-edit", None, Vec::new()),
        command(AGAIN, "commands.edit-again", None, Vec::new()),
        command(STOP, "commands.stop-edit", None, Vec::new()),
        TextPrompt {
            id: FIELD.into(),
            title_key: "edit.title".into(),
            placeholder_key: Some("edit.placeholder".into()),
            command: EDIT_AS.into(),
        }
        .into(),
        MenuItem {
            command: EDIT_HERE.into(),
            menu: Menu::Editor,
            group: 5,
            order: 20,
        }
        .into(),
        StatusItem {
            id: WORKS.into(),
            side: Side::Right,
            order: 94,
            initial: None,
        }
        .into(),
        BackgroundTask {
            id: TASK.into(),
            at_start: false,
        }
        .into(),
        Process { id: PROCESS.into() }.into(),
        card(PROPOSES, "edit.proposes", answers),
        card(FAILED, "edit.failed", again()),
        card(SAID_NOTHING, "edit.said-nothing", again()),
        card(TOO_LONG, "edit.too-long", Vec::new()),
        card(SECRET, "edit.secret", Vec::new()),
        card(STALE, "edit.stale", Vec::new()),
    ]
}

/// The last part of a path.
fn name_of(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

impl Agent {
    /// A command of this file; `None`: it is another one.
    pub(crate) async fn edit_command(
        &self,
        command: &str,
        text: Option<String>,
    ) -> Option<Result<(), ApiError>> {
        Some(match command {
            EDIT_HERE => self.ask_what_to_edit(),
            // An empty field asks for nothing.
            EDIT_AS => match text {
                Some(words) => self.edit_as(words).await,
                None => Ok(()),
            },
            ACCEPT => self.accept_the_edit().await,
            DISCARD => {
                lock(&self.editing).stage = Stage::Nothing;
                self.host.notifications.hide(PROPOSES.into())
            }
            AGAIN => {
                let words = match &lock(&self.editing).stage {
                    Stage::Field(asked) | Stage::Runs(asked, _) | Stage::Proposed(asked, _) => {
                        asked.words.clone()
                    }
                    Stage::Nothing => return Some(Ok(())),
                };
                let dialogs = &self.host.dialogs;
                dialogs.ask_text(FIELD.into(), words, None, Vec::new())
            }
            STOP => {
                self.stop_the_edit();
                Ok(())
            }
            _ => return None,
        })
    }

    fn ask_what_to_edit(&self) -> Result<(), ApiError> {
        if !self.host.project.is_trusted() {
            return self.tell(UNTRUSTED, Vec::new());
        }
        let documents = &self.host.documents;
        let Some(active) = documents.active() else {
            return Ok(());
        };
        let Some(document) = documents.text(active.path.clone()) else {
            return Ok(());
        };
        let name = || vec![("name", name_of(&active.path).to_owned())];
        if is_secret(&active.path) {
            return self.tell(SECRET, name());
        }
        let offset = |position| positions::offset(&document.text, position);
        let at = offset(active.selection.start)..offset(active.selection.end);
        if at.len() > MOST {
            return self.tell(TOO_LONG, Vec::new());
        }
        self.stop_the_edit();
        lock(&self.editing).stage = Stage::Field(Asked {
            path: active.path,
            whole: document.text,
            at,
            words: String::new(),
            refused: None,
        });
        let dialogs = &self.host.dialogs;
        dialogs.ask_text(FIELD.into(), String::new(), None, Vec::new())
    }

    /// The person has written what to do: about the text of now, which they may have changed since.
    async fn edit_as(&self, words: String) -> Result<(), ApiError> {
        let (mut asked, refused) = match &lock(&self.editing).stage {
            Stage::Field(asked) | Stage::Runs(asked, _) => (asked.clone(), None),
            Stage::Proposed(asked, text) => (asked.clone(), Some(text.clone())),
            Stage::Nothing => return Ok(()),
        };
        self.stop_the_edit();
        self.host.notifications.hide(PROPOSES.into())?;
        let (now, _) = self.text_of(&asked.path).await?;
        let Some(at) = asked.place_in(&now) else {
            return self.tell(STALE, vec![("name", name_of(&asked.path).to_owned())]);
        };
        (asked.whole, asked.at) = (now, at);
        (asked.words, asked.refused) = (words, refused);
        {
            let mut editing = lock(&self.editing);
            editing.number += 1;
            editing.stage = Stage::Runs(asked, None);
        }
        self.show_the_work(true);
        self.host.background.start(TASK.into())
    }

    /// The text of the open document and its version, else the one of the disk.
    async fn text_of(&self, path: &str) -> Result<(String, Option<u32>), ApiError> {
        let documents = &self.host.documents;
        match documents.text(path.to_owned()) {
            Some(document) => Ok((document.text, Some(document.version))),
            None => Ok((documents.read(path.to_owned()).await?, None)),
        }
    }

    fn show_the_work(&self, works: bool) {
        let status = works.then(|| Status {
            text: Message::new("edit.works"),
            tooltip: Some(Message::new("edit.works-tooltip")),
            level: StatusLevel::Normal,
            command: Some(STOP.into()),
            icon: None,
        });
        // Only the words in the status bar.
        let _ = self.host.status_bar.update(WORKS.into(), status);
    }

    /// Whoever works now has nobody who waits for it. What was asked stays, to be asked again.
    fn stop_the_edit(&self) {
        let process = {
            let mut editing = lock(&self.editing);
            let Stage::Runs(asked, process) = &editing.stage else {
                return;
            };
            let (asked, process) = (asked.clone(), *process);
            editing.number += 1;
            editing.stage = Stage::Field(asked);
            process
        };
        if let Some(process) = process {
            let _ = self.host.processes.kill(process);
        }
        self.show_the_work(false);
    }

    /// The task: runs the program and shows what it proposes.
    pub(crate) async fn edit_now(&self) -> Result<(), ApiError> {
        let (number, asked) = {
            let editing = lock(&self.editing);
            match &editing.stage {
                Stage::Runs(asked, None) => (editing.number, asked.clone()),
                _ => return Ok(()),
            }
        };
        let said = self.new_text(number, &asked).await;
        let text = said.map(|said| text_of(&said, asked.before()));
        {
            let mut editing = lock(&self.editing);
            if editing.number != number {
                return Ok(()); // stopped, or something else was asked
            }
            editing.stage = match &text {
                Ok(text) if !text.is_empty() && text != asked.before() => {
                    Stage::Proposed(asked.clone(), text.clone())
                }
                _ => Stage::Field(asked.clone()),
            };
        }
        self.show_the_work(false);
        let name = name_of(&asked.path);
        match text {
            Ok(text) if text.is_empty() || text == asked.before() => {
                self.tell(SAID_NOTHING, Vec::new())
            }
            Ok(text) => {
                self.show_the_difference(&asked, &text);
                self.tell(PROPOSES, vec![("name", name.to_owned())])
            }
            Err(reason) => self.tell(FAILED, vec![("reason", reason)]),
        }
    }

    fn show_the_difference(&self, asked: &Asked, text: &str) {
        let name = name_of(&asked.path);
        let language = self.host.documents.language_of(asked.path.clone());
        let arguments = vec![
            Argument::new("title", name),
            Argument::new("text", asked.whole.as_str()),
            // The name of the program is no word of a language.
            Argument::new("new-title", format!("{name} — {}", crate::TAB)),
            Argument::new("new-text", asked.with(text)),
            Argument::new("language", language),
        ];
        // Without the plugin git the question is still there.
        let _ = self.host.commands.execute(COMPARE_TEXT.into(), arguments);
    }

    /// What the program says, or why it says nothing.
    async fn new_text(&self, number: u64, asked: &Asked) -> Result<String, String> {
        let words = |error: ApiError| error.message;
        let processes = &self.host.processes;
        let (program, _) = self.settings();
        let command = ProcessCommand::new("/bin/sh", arguments(&program));
        let process = processes
            .start(PROCESS.into(), command)
            .await
            .map_err(words)?;
        let is_wanted = {
            let mut editing = lock(&self.editing);
            let is_wanted = editing.number == number;
            if let Stage::Runs(_, own) = &mut editing.stage
                && is_wanted
            {
                *own = Some(process);
            }
            is_wanted
        };
        if !is_wanted {
            let _ = processes.kill(process);
            return Err(String::new());
        }
        // A program that ends before it has read all says why itself.
        let _ = processes.write(process, asked.input().into_bytes());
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
                break None;
            }
        };
        let said = String::from_utf8_lossy(&said).into_owned();
        if code == Some(0) {
            return Ok(said);
        }
        let failed = String::from_utf8_lossy(&failed).into_owned();
        let mut why = failed.lines().chain(said.lines()).map(str::trim);
        let why = why.find(|line| !line.is_empty());
        Err(why.unwrap_or_default().chars().take(300).collect())
    }

    /// The text goes to its place in the file, one step of Undo, and the file comes to the front.
    async fn accept_the_edit(&self) -> Result<(), ApiError> {
        let (asked, text) = match &lock(&self.editing).stage {
            Stage::Proposed(asked, text) => (asked.clone(), text.clone()),
            _ => return Ok(()),
        };
        let (now, version) = self.text_of(&asked.path).await?;
        let stale = || self.tell(STALE, vec![("name", name_of(&asked.path).to_owned())]);
        let Some(at) = asked.place_in(&now) else {
            return stale();
        };
        let lines = positions::Lines::new(&now);
        let range = lines.range(&now, at);
        let edits = DocumentEdits {
            path: asked.path.clone(),
            version,
            edits: vec![TextEdit::new(range, text)],
        };
        match self.host.documents.apply(vec![edits]).await {
            Ok(()) => {}
            Err(error) if error.code == "documents.stale" => return stale(),
            Err(error) => return Err(error),
        }
        lock(&self.editing).stage = Stage::Nothing;
        self.host.notifications.hide(PROPOSES.into())?;
        let arguments = vec![
            Argument::new("path", asked.path),
            Argument::new("line", i64::from(range.start.line)),
            Argument::new("character", i64::from(range.start.character)),
        ];
        self.host.commands.execute(OPEN_FILE.into(), arguments)
    }
}

fn arguments(program: &str) -> Vec<String> {
    let arguments = [
        "-c",
        RUN,
        "sh",
        program,
        "-p",
        WORDS,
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

/// The new text alone, without a fence that stands around it all the same, with the end of the text before: the program ends
/// its answer with a break of its own.
fn text_of(said: &str, before: &str) -> String {
    let trimmed = said.trim();
    let inside = trimmed
        .strip_prefix("```")
        .and_then(|said| said.strip_suffix("```"));
    // The first line of a fence may name a language.
    let said = inside.map_or(said, |inside| {
        inside.split_once('\n').map_or(inside, |(_, rest)| rest)
    });
    let said = said.trim_end_matches(['\n', '\r']);
    if said.trim().is_empty() {
        return String::new();
    }
    match before.ends_with('\n') {
        true => format!("{said}\n"),
        false => said.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn asked(whole: &str, at: ops::Range<usize>) -> Asked {
        Asked {
            path: "src/a.ts".into(),
            whole: whole.into(),
            at,
            words: "Make it a constant".into(),
            refused: None,
        }
    }

    #[test]
    fn l34_lg124_what_the_program_reads() {
        let mut one = asked("a;\nlet b;\nc;\n", 3..10);
        assert_eq!(one.before(), "let b;\n");
        let input = one.input();
        let expected = format!(
            "The request: Make it a constant\n\nThe file src/a.ts:\n\na;\n{FROM}let b;\n{TO}c;\n"
        );
        assert_eq!(input, expected);
        one.refused = Some("var b;".into());
        assert!(
            one.input()
                .contains("did not take it:\n\nvar b;\n\nThe file")
        );
        for mark in [FROM, TO] {
            assert!(WORDS.contains(mark));
        }
        // Whole lines around the place, as many as there is room for.
        let line = "строка\n";
        let long = line.repeat(MOST / line.len());
        let whole = format!("{long}here\n{long}");
        let input = asked(&whole, long.len()..long.len() + 5).input();
        assert!(
            input.len() < MOST + 500 && input.contains(&format!("{line}{FROM}here\n{TO}{line}"))
        );
        let first = input.split_once(":\n\n").unwrap().1;
        assert!(first.starts_with(line) && input.ends_with("строка"));
        let given = arguments("/opt/claude");
        assert_eq!(given[2..5], ["sh", "/opt/claude", "-p"]);
        let tools = given.iter().position(|one| one == "--tools").unwrap();
        assert_eq!(given[tools + 1..tools + 3], ["", "--strict-mcp-config"]);
    }

    #[test]
    fn l34_lg124_the_text_alone() {
        assert_eq!(text_of("  const b;\n", "  let b;"), "  const b;");
        assert_eq!(text_of("  const b;\n", "  let b;\n"), "  const b;\n");
        assert_eq!(text_of("```ts\n  const b;\n```\n", "b\n"), "  const b;\n");
        assert_eq!(text_of("```\nconst b;\n```", ""), "const b;");
        assert_eq!(text_of(" \n", "b\n"), "");
    }

    /// What the person writes over the place or under it does not take the place away; what they write in it does.
    #[test]
    fn l34_lg124_the_place_in_the_text_of_now() {
        let one = asked("a;\nlet b;\nc;\n", 3..10);
        assert_eq!(one.place_in("a;\nlet b;\nc;\n"), Some(3..10));
        assert_eq!(one.place_in("a;\nlet b;\nmore;\nc;\n"), Some(3..10));
        assert_eq!(one.place_in("first;\na;\nlet b;\nc;\n"), Some(10..17));
        assert_eq!(one.place_in("a;\nlet B;\nc;\n"), None);
        assert_eq!(one.place_in(""), None);
        assert_eq!(one.with("const b;\n"), "a;\nconst b;\nc;\n");
        // At the caret, where nothing is selected.
        let new = asked("a;\nc;\n", 3..3);
        assert_eq!(new.with("b;\n"), "a;\nb;\nc;\n");
        assert_eq!(new.place_in("first;\na;\nc;\n"), Some(10..10));
    }
}
