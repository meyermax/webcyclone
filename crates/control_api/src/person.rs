//! What the command `webcyclone` of a terminal asks the program that runs (U20, UI-175, docs/decisions/0190). It comes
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
    client::{self, Choice},
    handler::Face,
    socket,
    table::{Example, KIB, Kind, Limits, MIB, Method, Runs, Scope, Source, methods},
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
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct OpenPathsInput {
    /// Without any the program only comes to the front.
    pub paths: Vec<OpenPath>,
}

/// The program took them: what cannot be opened it says in its window.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct OpenPathsAnswer {}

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
}

pub(crate) fn find(name: &str) -> Option<&'static Method> {
    METHODS.iter().find(|method| method.name == name)
}

/// Asks the program that runs with this data directory to open the paths; of several, the one with a project that has
/// the first path, else the last one of them. `control.not-running` when there is none. Waits for the answer.
pub fn ask_to_open(data_dir: &Path, input: &OpenPathsInput) -> Result<(), ApiError> {
    let caller = Caller {
        agent: Face::Socket.unnamed(),
        face: Face::Socket,
    };
    let mut choice = Choice {
        cwd: input.paths.first().map(|first| PathBuf::from(&first.path)),
        ..Choice::default()
    };
    let mut chosen = client::connect_chosen(data_dir, &choice, &caller);
    let is_many = |error: &ApiError| error.code == ErrorCode::ControlManyProcesses.as_str();
    if chosen.as_ref().is_err_and(is_many) {
        let candidates = socket::candidates(data_dir);
        choice.pid = candidates.last().map(|last| last.pid);
        chosen = client::connect_chosen(data_dir, &choice, &caller);
    }
    let input = serde_json::to_value(input).unwrap_or_default();
    let input = wire::with_meta(input, &caller);
    let asked = chosen?.client.call(METHODS[0].name, input);
    asked.map(drop).map_err(|(_, error)| error)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Handlers, table};

    /// U20, AG-7: the program answers what the command of a terminal asks, and nothing that an agent reads names it.
    #[test]
    fn u20_ag7_the_methods_of_the_person_are_not_in_the_table() {
        let mut handlers = Handlers::<()>::new();
        handlers.main::<OpenPaths>(|_, _, _| Ok(OpenPathsAnswer {}));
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
                column: None,
            }]
        );
        assert_eq!(serde_json::to_string(&example).unwrap(), written);
        assert!(read(r#"{"paths":[{"path":"/a","row":1}]}"#).is_err());
    }
}
