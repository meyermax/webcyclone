//! What the command `webcyclone` of a terminal asks the program that runs (U20, U49, UI-175, UI-176,
//! docs/decisions/0190). It comes
//! through the socket of the control API, with its checks of who connects, and it is the person's: no method here is in
//! the table, so the reference, the tools of MCP and the help of `ctl` do not name it, and `ctl` does not call it.
//!
//! Nothing here is a secret from an agent: a program of the same user reaches the socket, and all it can do is to show a
//! file or a directory, as `open -a WebCyclone` does. An agent has `commands.execute` with `editor.open-file`, which
//! does not take the window from the person.

use std::{
    path::{Path, PathBuf},
    time::Duration,
};

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use webcyclone_core::{ErrorCode, api::errors::ApiError};

use crate::{
    client::{self, Choice, Client},
    handler::Face,
    socket,
    table::{self, Example, KIB, Kind, Limits, MIB, Method, Runs, Scope, Source, Spec, methods},
    wire::{self, Caller},
};

/// A file or a directory to open.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct OpenPath {
    /// Absolute.
    pub path: String,
    /// The line of the caret, from one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line: Option<u32>,
    /// The column of the caret, from one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub column: Option<u32>,
    /// Absolute: the old file of a comparison, whose new one is `path`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub against: Option<String>,
    /// Absolute: the text between both in a comparison of three.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub middle: Option<String>,
    /// git keeps a conflict of the file: it opens in the window of a merge.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub is_in_conflict: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct OpenPathsInput {
    /// Without any the program only comes to the front.
    pub paths: Vec<OpenPath>,
    /// The directory of the terminal: a file of no open project opens in the project that has this directory.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub near: Option<String>,
    /// The command waits until the person closed all of them.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub waits: bool,
}

/// The program took them: what cannot be opened it says in its window.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct OpenPathsAnswer {
    /// What to ask [`VisitLasts`] about, for a command that waits.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub visit: Option<u64>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VisitInput {
    pub visit: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct VisitAnswer {
    /// Something of it is open.
    pub lasts: bool,
    /// Why something of it did not open.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failed: Option<String>,
}

/// An edit that Claude Code asks the person about (L11, LG-135, docs/decisions/0212): the hook of its session asks for the
/// answer with [`crate::hook`].
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ProposeEditInput {
    /// The root of the project, absolute.
    pub project: String,
    /// Of the file, from the root.
    pub path: String,
    /// The text of the file now, empty for a new one, and the one after the edit.
    pub old: String,
    pub new: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ProposeEditAnswer {
    /// What to ask [`EditIsAnswered`] about; absent: no window has the project.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub edit: Option<u64>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct EditInput {
    pub edit: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum Answered {
    NotYet,
    Accepted,
    Rejected,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct EditAnswer {
    /// Absent: nobody is asked about it any more.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub answered: Option<Answered>,
    /// What the person says to the agent with it.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub words: String,
}

methods! {
    OpenPaths(OpenPathsInput) -> OpenPathsAnswer {
        name: "person.open-paths",
        summary: "Opens files and directories from a terminal in the window of their project.",
        text: "A directory opens as a project; a file in the open project it is in, else in the one in front.",
        // It changes nothing, so it works with `--safe-mode` too.
        kind: Kind::Read(&[Source::Application]),
        scope: Scope::Application,
        runs: Runs::Main,
        limits: Limits { input: MIB, output: KIB, time: Duration::from_secs(15) },
        example: Example {
            input: r#"{"paths":[{"path":"/Users/me/projects/shop/src/app.ts","line":12}]}"#,
            output: "{}",
        },
        errors: &[],
        since: "0.1.0",
    }
    VisitLasts(VisitInput) -> VisitAnswer {
        name: "person.visit-lasts",
        summary: "Whether the person still has open what a command of a terminal opened and waits for.",
        text: "The end of a visit is told once.",
        kind: Kind::Read(&[Source::Application]),
        scope: Scope::Application,
        // Asked several times a second, also while the window is busy.
        runs: Runs::Server,
        limits: Limits { input: KIB, output: 16 * KIB, time: Duration::from_secs(5) },
        example: Example { input: r#"{"visit":1}"#, output: r#"{"lasts":true}"# },
        errors: &[],
        since: "0.1.0",
    }
    ProposeEdit(ProposeEditInput) -> ProposeEditAnswer {
        name: "person.propose-edit",
        summary: "Shows the person how an edit of Claude Code changes a file, and asks whether it may.",
        text: "Nothing is written: Claude Code edits the file itself when the person agreed.",
        kind: Kind::Read(&[Source::Application]),
        scope: Scope::Application,
        runs: Runs::Main,
        limits: Limits { input: 4 * MIB, output: KIB, time: Duration::from_secs(15) },
        example: Example {
            input: r#"{"project":"/Users/me/projects/shop","path":"src/app.ts","old":"let a;\n","new":"let b;\n"}"#,
            output: r#"{"edit":1}"#,
        },
        errors: &[],
        since: "0.12.0",
    }
    EditIsAnswered(EditInput) -> EditAnswer {
        name: "person.edit-is-answered",
        summary: "What the person answered about an edit of Claude Code.",
        text: "The answer is told once.",
        kind: Kind::Read(&[Source::Application]),
        scope: Scope::Application,
        // Asked several times a second, also while the window is busy.
        runs: Runs::Server,
        limits: Limits { input: KIB, output: 64 * KIB, time: Duration::from_secs(5) },
        example: Example { input: r#"{"edit":1}"#, output: r#"{"answered":"not-yet"}"# },
        errors: &[],
        since: "0.12.0",
    }
}

pub(crate) fn find(name: &str) -> Option<&'static Method> {
    METHODS.iter().find(|method| method.name == name)
}

/// How often a command that waits asks whether the person is done.
pub(crate) const LOOK_EVERY: Duration = Duration::from_millis(200);

/// What the program answered, and the connection for the questions after it.
pub struct Opened {
    client: Client,
    caller: Caller,
    visit: Option<u64>,
}

/// How the wait for the person ended.
#[derive(Debug, PartialEq, Eq)]
pub enum Ended {
    /// Everything is closed, or the program ended.
    Closed,
    /// Something did not open: why.
    NotOpened(String),
}

/// Asks the program that runs with this data directory to open the paths; of several, the one with a project that has
/// the first path, else the last one of them. `control.not-running` when there is none. Waits for the answer.
pub fn ask_to_open(data_dir: &Path, input: &OpenPathsInput) -> Result<Opened, ApiError> {
    let caller = Caller {
        agent: Face::Socket.unnamed(),
        face: Face::Socket,
    };
    let first = input.paths.first().map(|first| &first.path);
    // git compares copies in the directory for temporary files.
    let compared = input.paths.iter().any(|path| path.against.is_some());
    let first = input.near.as_ref().filter(|_| compared).or(first);
    let mut choice = Choice {
        cwd: first.map(PathBuf::from),
        ..Choice::default()
    };
    let mut chosen = client::connect_chosen(data_dir, &choice, &caller);
    let is_many = |error: &ApiError| error.code == ErrorCode::ControlManyProcesses.as_str();
    if chosen.as_ref().is_err_and(is_many) {
        let candidates = socket::candidates(data_dir);
        choice.pid = candidates.last().map(|last| last.pid);
        chosen = client::connect_chosen(data_dir, &choice, &caller);
    }
    let mut client = chosen?.client;
    let OpenPathsAnswer { visit } = ask::<OpenPaths>(&mut client, &caller, input)?;
    Ok(Opened {
        client,
        caller,
        visit,
    })
}

/// Calls a method of the person.
pub(crate) fn ask<M: Spec>(
    client: &mut Client,
    caller: &Caller,
    input: &impl Serialize,
) -> Result<M::Output, ApiError> {
    let input = serde_json::to_value(input).unwrap_or_default();
    let answer = client.call(M::METHOD.name, wire::with_meta(input, caller));
    table::parse(M::METHOD.name, answer.map_err(|(_, error)| error)?)
}

impl Opened {
    /// Waits until the person is done with what was opened. A program that ends closes its windows: that is the end of
    /// the visit too.
    pub fn wait(mut self) -> Result<Ended, ApiError> {
        let Some(visit) = self.visit else {
            return Ok(Ended::Closed);
        };
        let gone = ErrorCode::ControlDisconnected.as_str();
        loop {
            let input = VisitInput { visit };
            match ask::<VisitLasts>(&mut self.client, &self.caller, &input) {
                Ok(VisitAnswer { lasts: true, .. }) => std::thread::sleep(LOOK_EVERY),
                Ok(answer) => return Ok(answer.failed.map_or(Ended::Closed, Ended::NotOpened)),
                Err(error) if error.code == gone => return Ok(Ended::Closed),
                Err(error) => return Err(error),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Handlers;

    /// U20, AG-7: the program answers what the command of a terminal asks, and nothing that an agent reads names it.
    #[test]
    fn u20_ag7_the_methods_of_the_person_are_not_in_the_table() {
        let mut handlers = Handlers::<()>::new();
        handlers.main::<OpenPaths>(|_, _, _| Ok(OpenPathsAnswer::default()));
        handlers.server::<VisitLasts>(|_, _| Ok(VisitAnswer::default()));
        handlers.main::<ProposeEdit>(|_, _, _| Ok(ProposeEditAnswer::default()));
        handlers.server::<EditIsAnswered>(|_, _| Ok(EditAnswer::default()));
        for method in METHODS {
            assert!(handlers.get(method.name).is_some(), "{}", method.name);
            assert!(table::find(method.name).is_none(), "{}", method.name);
            assert_eq!(table::name_problem(method.name), None);
        }
        assert_eq!(handlers.methods().count(), 0);
    }

    /// U20: a line and a column may be left out; a parameter that is not known is refused.
    #[test]
    fn u20_a_path_may_have_no_place() {
        let read = |text: &str| serde_json::from_str::<OpenPathsInput>(text);
        let written = METHODS[0].example.input;
        let example = read(written).unwrap();
        assert_eq!(
            example.paths,
            [OpenPath {
                path: "/Users/me/projects/shop/src/app.ts".into(),
                line: Some(12),
                ..OpenPath::default()
            }]
        );
        assert_eq!(serde_json::to_string(&example).unwrap(), written);
        assert!(read(r#"{"paths":[{"path":"/a","row":1}]}"#).is_err());
    }
}
