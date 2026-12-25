//! What Claude Code of a tab of the terminal hears with each message of the person (L10, LG-133, docs/decisions/0212):
//! the file they are at and what is selected there. Claude Code runs `webcyclone ctl hook user-prompt` by the hook of the
//! folder of its session ([`crate::claude_session`]) and adds what it prints to the message.
//!
//! The hook asks this process the same methods as an agent would — `settings.list`, `documents.list`, `documents.text` — and
//! never holds the message: when something is not there it prints nothing. The person turns it off with the setting
//! [`SETTING`]; the files with passwords and keys are never named.
//!
//! The same hook puts the message into the local history of the project (L37, LG-142, [`BEGIN_TURN`]): what changes after it is
//! the work of the agent, which the person looks through and takes back.
//!
//! The other hooks ([`HOOKS`]) only tell the plugin `agent` how the session is (L38, LG-138): it began, asks whether it may do
//! something, is done with the message, is over.

use std::{
    io::{IsTerminal as _, Read as _},
    path::Path,
    time::Duration,
};

use serde_json::{Value, json};
use webcyclone_core::api::secret_files::is_secret;

use crate::{
    client,
    ctl::{self, Target},
    documents::{ActiveEditor, DocumentsListAnswer, DocumentsTextAnswer},
    handler::Face,
    settings::SettingsListAnswer,
    wire,
};

/// The event of the message of a person.
pub const USER_PROMPT: &str = "user-prompt";
/// The hooks of Claude Code, the kinds of the event that are meant, and the names of the events here.
pub const HOOKS: &[(&str, Option<&str>, &str)] = &[
    ("SessionStart", None, "session-start"),
    ("UserPromptSubmit", None, USER_PROMPT),
    (
        "Notification",
        Some("permission_prompt|elicitation_dialog"),
        "asks",
    ),
    ("Stop", None, "stop"),
    ("SessionEnd", None, "session-end"),
];
/// The command of the plugin `agent` that hears of them, and the variable with the number of the tab of the session, which the
/// plugin gave it.
pub const SESSION_EVENT: &str = "agent.session-event";
pub const TAB_VARIABLE: &str = "WEBCYCLONE_AGENT_TAB";
/// Claude Code waits for a hook so long.
pub const PATIENCE: Duration = Duration::from_secs(5);
/// The command of the local history that notes the message, and its argument.
pub const BEGIN_TURN: &str = "local-history.begin-turn";
const TEXT: &str = "text";
/// Whether the person lets an agent hear it (`agent.share-selection` of the plugin `agent`).
pub const SETTING: &str = "agent.share-selection";

/// A longer selection is named by its lines only: the agent reads the file itself. Claude Code takes 10,000 characters of a
/// hook, the words around the selection too, and puts more than that into a file.
const MOST_LINES: usize = 200;
const MOST_BYTES: usize = 8 * 1024;
/// What Claude Code says of the event: the message with it. A bigger one is noted without its words.
const MOST_INPUT: u64 = 1024 * 1024;
/// The local history keeps the first line; so many characters have it.
const WORDS: usize = 300;

/// Prints what the agent hears about an event; an event of another version of the folder is nothing.
pub fn run(data_dir: &Path, target: &Target, event: &str) {
    if HOOKS.iter().any(|(_, _, name)| *name == event)
        && let Some(words) = asked(data_dir, target, event, &input())
    {
        print!("{words}");
    }
}

/// What a hook says: the session, and the beginning of the message of the person when it is about one.
#[derive(Debug, Default, PartialEq, Eq)]
struct Input {
    session: String,
    message: String,
}

fn input() -> Input {
    let input = std::io::stdin();
    let mut said = Vec::new();
    // Nobody gives it to a hook that a person runs in a terminal.
    if !input.is_terminal() {
        let _ = input.lock().take(MOST_INPUT).read_to_end(&mut said);
    }
    read(&said)
}

fn read(input: &[u8]) -> Input {
    let said: Option<Value> = serde_json::from_slice(input).ok();
    let of = |key: &str| {
        let text = said.as_ref().and_then(|said| said.get(key)?.as_str());
        text.unwrap_or_default().trim_start()
    };
    Input {
        session: of("session_id").to_owned(),
        message: of("prompt").chars().take(WORDS).collect(),
    }
}

fn asked(data_dir: &Path, target: &Target, event: &str, input: &Input) -> Option<String> {
    let caller = ctl::caller(Face::Ctl, target.agent.as_ref(), None);
    let chosen = client::connect_chosen(data_dir, &target.choice, &caller).ok()?;
    let project = chosen.project;
    let mut client = chosen.client;
    let mut ask = |method: &str, input: Value| {
        let input = ctl::with_project(method, input, project.as_deref());
        client.call(method, wire::with_meta(input, &caller)).ok()
    };
    let mut told = json!({ "event": event, "session": input.session, "words": input.message });
    let tab = std::env::var(TAB_VARIABLE).ok();
    if let Some(tab) = tab.and_then(|tab| tab.parse::<u32>().ok()) {
        told["tab"] = tab.into();
    }
    let told = json!({ "command": SESSION_EVENT, "arguments": told });
    let _ = ask("commands.execute", told);
    if event != USER_PROMPT {
        return None;
    }
    let begins = json!({ "command": BEGIN_TURN, "arguments": { TEXT: input.message } });
    let _ = ask("commands.execute", begins);
    let settings = ask("settings.list", json!({ "prefix": SETTING }))?;
    let settings: SettingsListAnswer = serde_json::from_value(settings).ok()?;
    let mut settings = settings.settings.iter();
    let setting = settings.find(|setting| setting.key == SETTING)?;
    if serde_json::to_value(&setting.value).ok()? != json!(true) {
        return None;
    }
    let documents = ask("documents.list", json!({}))?;
    let documents: DocumentsListAnswer = serde_json::from_value(documents).ok()?;
    let active = documents.active?;
    let is_selected = active.selection.start != active.selection.end;
    let text = is_selected
        .then(|| ask("documents.text", json!({ "path": active.path })))
        .flatten();
    let text: Option<DocumentsTextAnswer> = text.and_then(|text| serde_json::from_value(text).ok());
    said(&active, text.as_ref())
}

/// The words for the agent; `None`: the file is not for it.
fn said(active: &ActiveEditor, text: Option<&DocumentsTextAnswer>) -> Option<String> {
    let path = &active.path;
    if is_secret(path) {
        return None;
    }
    let (start, end) = (active.selection.start, active.selection.end);
    let selected = text
        // The text changed between the two answers: the places are of the old one.
        .filter(|text| text.version == active.version)
        .and_then(|text| {
            between(
                &text.text,
                (start.line, start.character),
                (end.line, end.character),
            )
        });
    let mut words =
        format!("The person has {path} open in front in WebCyclone, the IDE of this session.");
    if start != end {
        // The line where only its start is selected is not one of them.
        let last = match end.character == 0 && end.line > start.line {
            true => end.line,
            false => end.line + 1,
        };
        let first = start.line + 1;
        let lines = match first == last {
            true => format!("line {first}"),
            false => format!("lines {first}-{last}"),
        };
        words.push_str(&format!(" In it {lines} are selected"));
        match selected {
            Some(selected) => {
                words.push_str(&format!(":\n<selection>\n{selected}\n</selection>\n"));
            }
            None => words.push_str(". "),
        }
        if text.is_some_and(|text| text.modified) {
            words.push_str("The file has changes that are not saved: the disk has another text. ");
        }
    } else {
        words.push(' ');
    }
    words.push_str("It may have nothing to do with the message.\n");
    Some(words)
}

/// The text between two places in lines and UTF-16 code units; `None`: it is too long, or the places are not in it.
fn between(text: &str, start: (u32, u32), end: (u32, u32)) -> Option<&str> {
    let offset = |(line, character): (u32, u32)| {
        let line = usize::try_from(line).ok()?;
        let begins = match line {
            0 => 0,
            line => text.match_indices('\n').nth(line - 1)?.0 + 1,
        };
        let line = text[begins..].split('\n').next()?;
        let mut units = 0;
        for (at, sign) in line.char_indices() {
            if units >= character {
                return Some(begins + at);
            }
            units += u32::try_from(sign.len_utf16()).ok()?;
        }
        Some(begins + line.len())
    };
    let selected = text.get(offset(start)?..offset(end)?)?;
    let is_short = selected.len() <= MOST_BYTES && selected.lines().count() <= MOST_LINES;
    is_short.then_some(selected)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::{Position, Range};

    fn at(line: u32, character: u32) -> Position {
        Position { line, character }
    }

    fn active(path: &str, start: Position, end: Position) -> ActiveEditor {
        ActiveEditor {
            path: path.into(),
            version: 3,
            selection: Range { start, end },
            caret: end,
        }
    }

    fn text(version: u32, modified: bool, text: &str) -> DocumentsTextAnswer {
        DocumentsTextAnswer {
            path: "src/cart.ts".into(),
            version,
            modified,
            text: text.into(),
        }
    }

    #[test]
    fn l10_lg133_the_file_and_the_selection() {
        let code = "let a;\nlet sum = 'Итого 👋';\nlet c;\n";
        let words =
            |active: &ActiveEditor, text: Option<&DocumentsTextAnswer>| said(active, text).unwrap();
        let none = active("src/cart.ts", at(1, 4), at(1, 4));
        assert_eq!(
            words(&none, None),
            "The person has src/cart.ts open in front in WebCyclone, the IDE of this session. It may have nothing to \
             do with the message.\n"
        );
        // `👋` is two units.
        let some = active("src/cart.ts", at(1, 11), at(1, 19));
        let said = words(&some, Some(&text(3, false, code)));
        assert!(
            said.contains("line 2 are selected:\n<selection>\nИтого 👋\n</selection>\n"),
            "{said}"
        );
        assert!(!said.contains("not saved"));
        let lines = active("src/cart.ts", at(0, 0), at(2, 0));
        let said = words(&lines, Some(&text(3, true, code)));
        assert!(
            said.contains("lines 1-2 are selected:\n<selection>\nlet a;\n"),
            "{said}"
        );
        assert!(said.contains("not saved"));
        // Another version: the lines are named, the text is not.
        let said = words(&lines, Some(&text(4, false, code)));
        assert!(
            said.contains("lines 1-2 are selected. ") && !said.contains("<selection>"),
            "{said}"
        );
    }

    #[test]
    fn l37_lg142_the_beginning_of_a_message() {
        let of = |input: &str| read(input.as_bytes());
        let input = r#"{"session_id":"11-aa","prompt":"\n Почини сумму\nи тесты"}"#;
        let expected = Input {
            session: "11-aa".into(),
            message: "Почини сумму\nи тесты".into(),
        };
        assert_eq!(of(input), expected);
        for nothing in ["", "no json", "{}", r#"{"prompt":1}"#] {
            assert_eq!(of(nothing), Input::default(), "{nothing}");
        }
        let long = json!({ "prompt": "д".repeat(WORDS + 5) }).to_string();
        assert_eq!(of(&long).message.chars().count(), WORDS);
    }

    #[test]
    fn l10_lg133_what_an_agent_does_not_hear() {
        for path in [
            ".env",
            "config/.env.local",
            "keys/server.PEM",
            "id_rsa",
            "a/credentials",
            "secrets.yaml",
        ] {
            assert_eq!(
                said(&active(path, at(0, 0), at(1, 0)), None),
                None,
                "{path}"
            );
        }
        for path in [
            "src/environment.ts",
            "src/keys.ts",
            "docs/secrets-of-rust.md",
        ] {
            assert!(
                said(&active(path, at(0, 0), at(0, 0)), None).is_some(),
                "{path}"
            );
        }
        let many = "a\n".repeat(MOST_LINES + 1);
        assert_eq!(between(&many, (0, 0), (MOST_LINES as u32 + 1, 0)), None);
        assert!(between(&many, (0, 0), (MOST_LINES as u32, 0)).is_some());
        assert_eq!(between("one", (3, 0), (4, 0)), None);
    }
}
