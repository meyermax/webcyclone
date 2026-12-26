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
//! When Claude Code is about to ask the person whether it may change a file ([`EDIT`]), the window asks instead, with the
//! difference (L11, LG-135): the hook waits for the answer and gives it to Claude Code. The person turns it on with
//! [`REVIEW_EDITS`]; without an answer, a window or a file that it understands, the question of the terminal stays.
//!
//! The other hooks ([`HOOKS`]) only tell the plugin `agent` how the session is (L38, LG-138): it began, asks whether it may do
//! something, goes on after the answer, is done with the message, is over.

use std::{
    io::{IsTerminal as _, Read as _},
    path::Path,
    time::{Duration, Instant},
};

use serde_json::{Value, json};
use webcyclone_core::api::secret_files::is_secret;

use crate::{
    client,
    ctl::{self, Target},
    documents::{ActiveEditor, DocumentsListAnswer, DocumentsTextAnswer},
    handler::Face,
    person::{
        self, Answered, EditAnswer, EditInput, EditIsAnswered, ProposeEdit, ProposeEditInput,
    },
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
    ("PermissionRequest", Some("Edit|Write"), EDIT),
    ("PostToolBatch", None, GOES_ON),
    // A message ends in one of three ways: with the answer, with an error of the server, by Esc of the person.
    ("Stop", None, "stop"),
    ("StopFailure", None, "stop"),
    // Since 2.1.335; the versions before it leave out an event that they do not know.
    ("Interrupt", None, "stop"),
    ("SessionEnd", None, "session-end"),
];
/// What the agent did is done, and with it the question whether it may do it is answered. Once for all that it did at once.
pub const GOES_ON: &str = "goes-on";
/// Claude Code is about to ask whether it may change a file.
pub const EDIT: &str = "edit";
/// Whether the window asks about the edits (`agent.review-edits` of the plugin `agent`).
pub const REVIEW_EDITS: &str = "agent.review-edits";
/// The person thinks about an edit so long; then the question of the terminal is there.
const THINKS: Duration = Duration::from_secs(590);
/// A bigger file is not shown.
const MOST_TEXT: u64 = 1024 * 1024;

/// How long Claude Code waits for the hook of an event, in seconds.
pub const fn timeout_of(event: &str) -> u64 {
    // `==` of texts is not for constants.
    match event.as_bytes() {
        b"edit" => 600,
        _ => PATIENCE.as_secs(),
    }
}
/// Whether Claude Code goes on without waiting for the hook: it comes many times in the work on one message.
pub fn is_in_the_background(event: &str) -> bool {
    event == GOES_ON
}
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
    if !HOOKS.iter().any(|(_, _, name)| *name == event) {
        return;
    }
    let said = input();
    let answer = match event {
        EDIT => edit(data_dir, target, &said),
        // While a helper of the agent goes on, another one may still ask.
        GOES_ON if is_of_a_helper(&said) => None,
        _ => asked(data_dir, target, event, &read(&said)),
    };
    if let Some(answer) = answer {
        print!("{answer}");
    }
}

/// What a hook says: the session, and the beginning of the message of the person when it is about one.
#[derive(Debug, Default, PartialEq, Eq)]
struct Input {
    session: String,
    message: String,
}

/// All that Claude Code says to the hook.
fn input() -> Vec<u8> {
    let input = std::io::stdin();
    let mut said = Vec::new();
    // Nobody gives it to a hook that a person runs in a terminal.
    if !input.is_terminal() {
        let _ = input.lock().take(MOST_INPUT).read_to_end(&mut said);
    }
    said
}

fn read(input: &[u8]) -> Input {
    let said: Option<Value> = serde_json::from_slice(input).ok();
    let of = |key: &str| {
        let text = said.as_ref().and_then(|said| said.get(key)?.as_str());
        text.unwrap_or_default()
    };
    // What the person pasted stands between two lines of Claude Code, which are not their words.
    let is_a_mark = |line: &&str| {
        let mark = line.strip_prefix("</").or(line.strip_prefix('<'));
        mark.is_some_and(|mark| mark.starts_with("pasted_content "))
    };
    let lines = of("prompt").split_inclusive('\n');
    let message: String = lines.filter(|line| !is_a_mark(line)).collect();
    Input {
        session: of("session_id").trim_start().to_owned(),
        message: message.trim_start().chars().take(WORDS).collect(),
    }
}

/// Whether the hook is about a subagent, not about the agent that the person talks to.
fn is_of_a_helper(input: &[u8]) -> bool {
    let said: Option<Value> = serde_json::from_slice(input).ok();
    said.is_some_and(|said| said["agent_id"].is_string())
}

/// A file as an edit leaves it.
#[derive(Debug, PartialEq, Eq)]
struct Edited {
    /// From the root of the project.
    path: String,
    old: String,
    new: String,
}

/// What an edit makes of its file; `None`: it is not one of the project, not a text, or the edit does not fit it. Claude Code
/// says then what is wrong itself.
fn edited(input: &[u8], root: &Path) -> Option<Edited> {
    let said: Value = serde_json::from_slice(input).ok()?;
    let (tool, edit) = (said["tool_name"].as_str()?, &said["tool_input"]);
    let file = Path::new(edit["file_path"].as_str()?);
    // The links on the way are those of the directory: the file may not be there yet.
    let directory = file.parent()?.canonicalize().ok()?;
    let real = directory.join(file.file_name()?);
    let path = real.strip_prefix(root).ok()?.to_str()?.to_owned();
    if is_secret(&path) {
        return None;
    }
    let old = match std::fs::metadata(&real) {
        Ok(known) if known.is_file() && known.len() <= MOST_TEXT => {
            std::fs::read_to_string(&real).ok()?
        }
        Ok(_) => return None,
        Err(_) => String::new(),
    };
    let new = match tool {
        "Write" => edit["content"].as_str()?.to_owned(),
        "Edit" => {
            let (from, to) = (edit["old_string"].as_str()?, edit["new_string"].as_str()?);
            match old.matches(from).count() {
                _ if from.is_empty() => return None,
                0 => return None,
                1 => old.replacen(from, to, 1),
                _ if edit["replace_all"].as_bool() == Some(true) => old.replace(from, to),
                _ => return None,
            }
        }
        _ => return None,
    };
    (new.len() as u64 <= MOST_TEXT && new != old).then_some(Edited { path, old, new })
}

/// Asks the person in the window about an edit, and waits.
fn edit(data_dir: &Path, target: &Target, input: &[u8]) -> Option<String> {
    let caller = ctl::caller(Face::Ctl, target.agent.as_ref(), None);
    let chosen = client::connect_chosen(data_dir, &target.choice, &caller).ok()?;
    // The program knows the project by the name it was opened with, Claude Code names the real file.
    let project = chosen.project?;
    let root = Path::new(&project).canonicalize().ok()?;
    let mut client = chosen.client;
    let settings = ctl::with_project(
        "settings.list",
        json!({ "prefix": REVIEW_EDITS }),
        Some(&project),
    );
    let settings = client.call("settings.list", wire::with_meta(settings, &caller));
    if !is_on(settings.ok()?, REVIEW_EDITS) {
        return None;
    }
    let Edited { path, old, new } = edited(input, &root)?;
    let input = ProposeEditInput {
        project,
        path,
        old,
        new,
    };
    let edit = person::ask::<ProposeEdit>(&mut client, &caller, &input)
        .ok()?
        .edit?;
    let until = Instant::now() + THINKS;
    while Instant::now() < until {
        let answer = person::ask::<EditIsAnswered>(&mut client, &caller, &EditInput { edit });
        let EditAnswer { answered, words } = answer.ok()?;
        match answered? {
            Answered::NotYet => std::thread::sleep(person::LOOK_EVERY),
            answered => return Some(decision(answered == Answered::Accepted, &words)),
        }
    }
    None
}

/// The answer to Claude Code: with the words it hears why not.
fn decision(is_accepted: bool, words: &str) -> String {
    let decision = match (is_accepted, words) {
        (true, _) => json!({ "behavior": "allow" }),
        (false, "") => json!({
            "behavior": "deny", "message": "The person looked at this edit in WebCyclone and rejected it.",
        }),
        (false, words) => json!({
            "behavior": "deny",
            "message": format!("The person looked at this edit in WebCyclone and rejected it: {words}"),
        }),
    };
    let output = json!({ "hookEventName": "PermissionRequest", "decision": decision });
    json!({ "hookSpecificOutput": output }).to_string()
}

/// Whether a setting is on, by the answer of `settings.list`.
fn is_on(settings: Value, key: &str) -> bool {
    let settings: Option<SettingsListAnswer> = serde_json::from_value(settings).ok();
    let settings = settings.map(|answer| answer.settings).unwrap_or_default();
    let setting = settings.iter().find(|setting| setting.key == key);
    setting.is_some_and(|setting| {
        serde_json::to_value(&setting.value).is_ok_and(|value| value == json!(true))
    })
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
    if !is_on(settings, SETTING) {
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

    /// LG-135: the window gets the file as the edit leaves it; an edit that does not fit, a file outside of the project or
    /// with passwords is left to Claude Code.
    #[test]
    fn l11_lg135_what_an_edit_makes_of_a_file() {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path().canonicalize().unwrap();
        std::fs::create_dir(root.join("src")).unwrap();
        std::fs::write(root.join("src/a.ts"), "one\ntwo\none\n").unwrap();
        std::fs::write(root.join(".env"), "TOKEN=1\n").unwrap();
        let of = |tool: &str, file: &str, more: Value| {
            let mut input = more;
            input["file_path"] = root.join(file).to_str().unwrap().into();
            let said = json!({ "tool_name": tool, "tool_input": input }).to_string();
            edited(said.as_bytes(), &root).map(|edited| (edited.path, edited.old, edited.new))
        };
        let change = |from: &str, all: bool| json!({ "old_string": from, "new_string": "2", "replace_all": all });
        let old = "one\ntwo\none\n".to_owned();
        assert_eq!(
            of("Edit", "src/a.ts", change("two", false)),
            Some(("src/a.ts".into(), old.clone(), "one\n2\none\n".into()))
        );
        assert_eq!(
            of("Edit", "src/a.ts", change("one", true)).unwrap().2,
            "2\ntwo\n2\n"
        );
        for (from, why) in [("one", "two places"), ("three", "nowhere"), ("", "nothing")] {
            assert_eq!(of("Edit", "src/a.ts", change(from, false)), None, "{why}");
        }
        let written = json!({ "content": "new\n" });
        assert_eq!(
            of("Write", "src/b.ts", written.clone()),
            Some(("src/b.ts".into(), String::new(), "new\n".into()))
        );
        assert_eq!(of("Write", "../b.ts", written.clone()), None);
        assert_eq!(of("Write", ".env", written.clone()), None);
        assert_eq!(
            of("Write", "src/a.ts", json!({ "content": old })),
            None,
            "the same"
        );
        assert_eq!(of("Bash", "src/a.ts", written), None);
    }

    #[test]
    fn l11_lg135_the_answer_for_claude_code() {
        let of = |is_accepted, words| {
            let said: Value = serde_json::from_str(&decision(is_accepted, words)).unwrap();
            let output = &said["hookSpecificOutput"];
            assert_eq!(output["hookEventName"], "PermissionRequest");
            output["decision"].clone()
        };
        assert_eq!(of(true, ""), json!({ "behavior": "allow" }));
        let rejected = of(false, "Not so");
        assert_eq!(rejected["behavior"], "deny");
        assert!(
            rejected["message"]
                .as_str()
                .unwrap()
                .ends_with("rejected it: Not so")
        );
        assert_eq!((timeout_of(EDIT), timeout_of(USER_PROMPT)), (600, 5));
        assert!(THINKS.as_secs() < timeout_of(EDIT));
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
        let pasted =
            "<pasted_content id=\"7f\">\n\n<b>one</b>\n</pasted_content id=\"7f\">\nWhat is it?";
        let pasted = json!({ "prompt": pasted }).to_string();
        assert_eq!(of(&pasted).message, "<b>one</b>\nWhat is it?");
    }

    #[test]
    fn l38_lg138_a_helper_says_nothing_of_the_session() {
        assert!(is_of_a_helper(br#"{"session_id":"11-aa","agent_id":"a1"}"#));
        for of_the_agent in ["{\"session_id\":\"11-aa\"}", "", "no json"] {
            assert!(!is_of_a_helper(of_the_agent.as_bytes()), "{of_the_agent}");
        }
        let waited: Vec<&str> = HOOKS.iter().map(|(_, _, event)| *event).collect();
        let waited: Vec<&str> = waited
            .into_iter()
            .filter(|event| !is_in_the_background(event))
            .collect();
        let expected = [
            "session-start",
            USER_PROMPT,
            "asks",
            EDIT,
            "stop",
            "stop",
            "stop",
            "session-end",
        ];
        assert_eq!(waited, expected);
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
