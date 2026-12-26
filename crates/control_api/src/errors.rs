//! The errors of the control API (AG-6): how an `ApiError` rides in an error of JSON-RPC, and what each code of the
//! control API means — the data of the reference of errors that step 9 writes.
//!
//! JSON-RPC gives an error a number and a line. The number is the class: who is to blame — the message
//! (-32700, -32600), the name of the method (-32601), its parameters (-32602), the method that ran (-32000) or a
//! cancellation (-32800). The line is `<code>: <message>`, so that a client that shows only the line still says
//! what happened. `data` is the `ApiError` of the contract whole: code, place, message, expected, fix (report of the
//! probe of the channel, question 2). The codes are the ones of `core::ErrorCode`: one list of every code of the
//! core and of this API, none given twice.

use serde_json::{Value, json};
use webcyclone_core::{ErrorCode, api::errors::ApiError};

use crate::types::Error;

/// The classes of JSON-RPC 2.0.
pub mod class {
    pub const PARSE_ERROR: i64 = -32700;
    pub const INVALID_REQUEST: i64 = -32600;
    pub const METHOD_NOT_FOUND: i64 = -32601;
    pub const INVALID_PARAMS: i64 = -32602;
    /// A method ran and refused or failed: the reason is the `ApiError` in `data`.
    pub const METHOD_FAILED: i64 = -32000;
    /// Cancelled by the client (the number LSP gives the same).
    pub const CANCELLED: i64 = -32800;
}

/// The class of JSON-RPC of an error with this code. A line that is not JSON at all is `control.invalid-message` of
/// the class -32700: the server gives that class with [`to_rpc_of`].
pub fn class_of(code: &str) -> i64 {
    match code {
        "control.invalid-message"
        | "control.batch"
        | "control.duplicate-id"
        | "control.too-large"
        | "control.too-many" => class::INVALID_REQUEST,
        "control.unknown-method" => class::METHOD_NOT_FOUND,
        "control.invalid-params" => class::INVALID_PARAMS,
        "control.cancelled" => class::CANCELLED,
        _ => class::METHOD_FAILED,
    }
}

/// The member `error` of a response of JSON-RPC.
pub fn to_rpc(error: &ApiError) -> Value {
    to_rpc_of(class_of(&error.code), error)
}

/// The same with the class given: -32700 for a line that is not JSON.
pub fn to_rpc_of(class: i64, error: &ApiError) -> Value {
    json!({
        "code": class,
        "message": format!("{}: {}", error.code, error.message),
        "data": Error::from(error),
    })
}

/// Reads the member `error` of a response back: the class and the error. An error without `data` is not one of
/// WebCyclone: its line is all there is.
pub fn from_rpc(value: &Value) -> Option<(i64, ApiError)> {
    let class = value.get("code")?.as_i64()?;
    if let Some(data) = value.get("data") {
        let error: Error = serde_json::from_value(data.clone()).ok()?;
        return Some((class, error.into()));
    }
    let message = value.get("message").and_then(Value::as_str).unwrap_or("");
    Some((
        class,
        ErrorCode::ControlUnknownError.error(
            "the response",
            message,
            "an error of JSON-RPC with an ApiError in data",
            "check that the socket is the one of WebCyclone",
        ),
    ))
}

/// The parameters of `method` do not fit its input.
pub fn invalid_params(method: &str, problem: impl Into<String>) -> ApiError {
    ErrorCode::ControlInvalidParams.error(
        format!("method {method}, params"),
        problem,
        format!("parameters by name that match the input schema of {method}"),
        format!("see `webcyclone ctl {method} --help` or the tool {method} of MCP for the schema"),
    )
}

/// No method with this name answers.
pub fn unknown_method(name: &str) -> ApiError {
    unknown_method_among(name, crate::table::answering().map(|method| method.name))
}

/// No method with this name answers; these do (the ones a server has handlers for).
pub fn unknown_method_among<'a>(name: &str, answering: impl Iterator<Item = &'a str>) -> ApiError {
    let names: Vec<&str> = answering.collect();
    let shown = if names.is_empty() {
        "none yet".to_owned()
    } else {
        names.join(", ")
    };
    ErrorCode::ControlUnknownMethod.error(
        format!("method {name}"),
        format!("there is no method {name}"),
        format!("one of: {shown}"),
        "list the methods with `webcyclone ctl --help`, the tools of MCP or the page methods.md (`docs.get`)",
    )
}

/// What the reference of errors says about a code of the control API.
#[derive(Clone, Copy, Debug)]
pub struct About {
    pub code: ErrorCode,
    /// Where it comes from: which face, which methods.
    pub place: &'static str,
    /// What it means.
    pub meaning: &'static str,
    /// What was expected instead.
    pub expected: &'static str,
    /// How to fix it.
    pub fix: &'static str,
}

/// The codes of the control API with what they mean, for the reference of errors (AG-7; its page is made in
/// step 9). A test fails when a code of the control API is not here.
pub const ABOUT: &[About] = &[
    About {
        code: ErrorCode::ControlInvalidMessage,
        place: "the socket: any message",
        meaning: "the line is not JSON, or not a request of JSON-RPC 2.0",
        expected: "one JSON object per line with `jsonrpc: \"2.0\"`, `id`, `method` and `params`",
        fix: "send one request per line; the connection keeps working",
    },
    About {
        code: ErrorCode::ControlInvalidParams,
        place: "any method: `params`",
        meaning: "the parameters are not an object, lack a required field, have a field the method does not know or a value of another type",
        expected: "parameters by name that match the input schema of the method",
        fix: "read the schema in `webcyclone ctl <method> --help`, the tool of MCP or the page methods.md (`docs.get`)",
    },
    About {
        code: ErrorCode::ControlUnknownMethod,
        place: "the socket: `method`",
        meaning: "no method with this name answers in this version",
        expected: "a method of the page methods.md",
        fix: "list the methods with `webcyclone ctl --help` or the tools of MCP",
    },
    About {
        code: ErrorCode::ControlTooLarge,
        place: "the socket: a request longer than the limit of its method or than 1 MiB",
        meaning: "the request was skipped without being read",
        expected: "a request within the limit of the method (the page methods.md)",
        fix: "send less: fewer paths, a shorter value",
    },
    About {
        code: ErrorCode::ControlAnswerTooLarge,
        place: "any method: its answer",
        meaning: "the answer is longer than the limit of the method",
        expected: "an answer within the limit",
        fix: "ask for less: a `limit`, a `path`, a `prefix`, a narrower filter",
    },
    About {
        code: ErrorCode::ControlTooSlow,
        place: "the socket: a message that did not end within 10 s",
        meaning: "the connection is closed",
        expected: "a whole line at once",
        fix: "write the request in one go and connect again",
    },
    About {
        code: ErrorCode::ControlTooMany,
        place: "the socket: requests of one connection in flight",
        meaning: "more requests wait for their answers than a connection may have, or the answers that wait for \
                  their clients to read them hold more bytes than the process or the connection may keep",
        expected: "at most 8 requests in flight on a connection; at most 64 MiB of answers in the process and 32 MiB \
                   in a connection, each request counted by the largest answer of its method until its answer is made",
        fix: "read the answers before sending more, and ask for less at once",
    },
    About {
        code: ErrorCode::ControlTooManyConnections,
        place: "the socket: connecting",
        meaning: "the process has as many connections as it takes",
        expected: "fewer connections at once",
        fix: "close connections you do not use; try again",
    },
    About {
        code: ErrorCode::ControlDuplicateId,
        place: "the socket: `id`",
        meaning: "a request in flight on this connection has the same id",
        expected: "an id no request in flight has",
        fix: "give every request its own id",
    },
    About {
        code: ErrorCode::ControlBatch,
        place: "the socket: a JSON array",
        meaning: "batches of JSON-RPC are not taken",
        expected: "one request per line",
        fix: "send the requests one per line: they run at once anyway",
    },
    About {
        code: ErrorCode::ControlCancelled,
        place: "any method: cancelled by `rpc.cancel` or by closing the connection",
        meaning: "the method ended without an answer; what had not started is not done",
        expected: "—",
        fix: "call it again if you still need it",
    },
    About {
        code: ErrorCode::ControlSafeMode,
        place: "any method that acts",
        meaning: "WebCyclone runs with --safe-mode: the control API only reads",
        expected: "a method that reads",
        fix: "ask the person to start WebCyclone without --safe-mode",
    },
    About {
        code: ErrorCode::ControlPersonOnly,
        place: "commands.execute: `command`; settings.set, settings.reset: `key`; a call of the secrets by a plugin in a command an agent started",
        meaning: "the command or the setting gives or takes permissions or the trust, turns plugins or the control API on or off, answers or rolls back for the person; or a plugin reached its secrets in a command an agent started: only a person does it",
        expected: "a command without `closed` in commands.list, a setting that is not closed to an agent",
        fix: "ask the person to do it in WebCyclone; no setting allows it through the API",
    },
    About {
        code: ErrorCode::ControlPersonRefused,
        place: "a method that asks the person first, such as code.rename",
        meaning: "the person read the question in WebCyclone and pressed Deny: nothing was changed or run",
        expected: "a change or a run that the person agrees to",
        fix: "do not call again with the same input; ask the person in words what should be done instead",
    },
    About {
        code: ErrorCode::ControlPersonSilent,
        place: "a method that asks the person first, such as code.rename",
        meaning: "nobody answered the question in WebCyclone in time: nothing was changed or run",
        expected: "a person at the window of the project",
        fix: "tell the person that WebCyclone will ask, then call again when they are there",
    },
    About {
        code: ErrorCode::ControlChangedMeanwhile,
        place: "a method that asks the person first, such as code.rename",
        meaning: "what the person agreed to is not what is there now: a file or a command changed after the question, so \
                  nothing was done",
        expected: "files and commands that nobody changes while the person reads the question",
        fix: "call again: the person is asked about how it is now",
    },
    About {
        code: ErrorCode::ControlNameTaken,
        place: "code.rename: `to`",
        meaning: "the new name meets another thing with this name, and the code would mean something else",
        expected: "a name that is free wherever the renamed thing is used; the message lists the places",
        fix: "choose another name",
    },
    About {
        code: ErrorCode::ControlClipboard,
        place: "commands.execute: `command`; a call of the clipboard by a plugin in a command an agent started",
        meaning: "the command, or the plugin in a command an agent started, reads or writes the clipboard of the system, which the control API does not touch",
        expected: "a command that does not use the clipboard",
        fix: "change texts with the files or the commands of the editor instead",
    },
    About {
        code: ErrorCode::ControlForeignUser,
        place: "the socket: connecting",
        meaning: "the process on the other end runs as another user of the system",
        expected: "a client of the same user as WebCyclone",
        fix: "run the agent as the user who runs WebCyclone",
    },
    About {
        code: ErrorCode::ControlSocketUnavailable,
        place: "WebCyclone at start, `ctl`",
        meaning: "the socket of the control API could not be made or reached",
        expected: "a directory of data the user may write",
        fix: "see the message; the rest of WebCyclone works without the API",
    },
    About {
        code: ErrorCode::ControlPathTooLong,
        place: "WebCyclone at start",
        meaning: "no path for the socket fits the 103 bytes of the system",
        expected: "a shorter directory of data",
        fix: "set WEBCYCLONE_CONFIG_DIR to a shorter path",
    },
    About {
        code: ErrorCode::ControlNotRunning,
        place: "`ctl`, the bridge of MCP",
        meaning: "no WebCyclone of this user runs; `ctl` starts nothing",
        expected: "a running WebCyclone",
        fix: "ask the person to start WebCyclone",
    },
    About {
        code: ErrorCode::ControlNoSuchProcess,
        place: "`ctl --pid`, `ctl --project`",
        meaning: "no running WebCyclone has this id or this project open",
        expected: "a pid or a project from app.info",
        fix: "run `webcyclone ctl app.info` without them to see the processes",
    },
    About {
        code: ErrorCode::ControlManyProcesses,
        place: "`ctl`, the bridge of MCP",
        meaning: "several WebCyclone processes run and none was named",
        expected: "one process named by --pid or --project, or a current directory inside its project",
        fix: "add --pid or --project; the message lists the processes with their projects",
    },
    About {
        code: ErrorCode::ControlDisconnected,
        place: "`ctl`, the bridge of MCP",
        meaning: "the connection ended before the answer came: the process quit or crashed",
        expected: "an answer",
        fix: "check with app.info that WebCyclone runs, then call again",
    },
    About {
        code: ErrorCode::ControlUsage,
        place: "`ctl`: the command line",
        meaning: "the command line is not one `ctl` understands",
        expected: "`webcyclone ctl [--pid N] [--project <root>] <method> [--<parameter> <value>]… [--json '{…}']`",
        fix: "see `webcyclone ctl --help`",
    },
    About {
        code: ErrorCode::ControlInternal,
        place: "any method",
        meaning: "a mistake of WebCyclone: an answer that does not serialize, a method that ended without an answer",
        expected: "an answer or an error of the method",
        fix: "report it; call again",
    },
    About {
        code: ErrorCode::ControlUnknownError,
        place: "`ctl`, the bridge of MCP: reading a response",
        meaning: "the error has no ApiError in `data`: the other end is not WebCyclone",
        expected: "an error of JSON-RPC with an ApiError in data",
        fix: "check that the socket is the one of WebCyclone",
    },
    About {
        code: ErrorCode::ControlInvalidAgent,
        place: "the socket, `ctl`, the bridge of MCP: the name of the agent",
        meaning: "the name of the agent is not one line of printable characters of at most 64",
        expected: "a short printable name: `claude-code`",
        fix: "give another name; WebCyclone shows it to the person and in the history of the configuration",
    },
    About {
        code: ErrorCode::ControlProjectPlugin,
        place: "methods that change a plugin: `plugin`",
        meaning: "the plugin is a plugin of a project: its folder is in the repository of the project, not of the configuration, and a change there would not roll back",
        expected: "a global plugin, in the folder of the settings",
        fix: "change a plugin of a project with your own tools in the project; or create a global one with plugins.create",
    },
    About {
        code: ErrorCode::AppQuitting,
        place: "any method",
        meaning: "WebCyclone quits: no new call starts, calls in flight end with this",
        expected: "—",
        fix: "wait for the person to start WebCyclone again",
    },
    About {
        code: ErrorCode::ProjectClosed,
        place: "any method of a project",
        meaning: "the project closed while the method ran",
        expected: "an open project",
        fix: "call app.info for the open projects",
    },
    About {
        code: ErrorCode::ProjectNotOpen,
        place: "any method of a project: `project`",
        meaning: "no project with this root is open in this process, or none is open at all",
        expected: "a root from `projects` of app.info",
        fix: "pass a root app.info lists, or ask the person to open the project",
    },
    About {
        code: ErrorCode::ProjectAmbiguous,
        place: "any method of a project: `project` left out",
        meaning: "several projects are open and none was named",
        expected: "`project` with a root of app.info",
        fix: "pass `project`; the message lists the open ones",
    },
    About {
        code: ErrorCode::ProjectOpening,
        place: "documents.list, documents.text, diagnostics.list: `project`",
        meaning: "the project is being put together: the documents of a project of the last run are opening again, or \
                  its language servers are starting, one at a time in WebCyclone",
        expected: "a project whose documents are open and whose language servers run",
        fix: "call again in a moment",
    },
    About {
        code: ErrorCode::ProjectUntrusted,
        place: "the methods that change or run the code of a project: `project`",
        meaning: "the person has not said that they trust the project, so nothing of it is run or changed for an agent",
        expected: "a project that the person trusts",
        fix: "ask the person to trust the project in WebCyclone",
    },
    About {
        code: ErrorCode::DocsNotFound,
        place: "docs.get: `path`",
        meaning: "there is no page with this path",
        expected: "a path from docs.list",
        fix: "call docs.list",
    },
    About {
        code: ErrorCode::ContractUnknownPoint,
        place: "contract.get: `name`",
        meaning: "the contract has no extension point with this name",
        expected: "a name from contract.list",
        fix: "call contract.list",
    },
    About {
        code: ErrorCode::DocumentsNotOpen,
        place: "documents.text: `path`",
        meaning: "no document with this path is open in the project",
        expected: "a path from documents.list",
        fix: "read a file that is not open from the disk",
    },
    About {
        code: ErrorCode::ToolWindowsHidden,
        place: "tool-windows.content: `window`",
        meaning: "the tool window is registered but not open: its place is closed or another window of its side is in front of it, so the person does not see it and WebCyclone asks its plugin for nothing",
        expected: "a tool window that is open",
        fix: "show it with the command its `fix` names (commands.execute), then read it again",
    },
    About {
        code: ErrorCode::WindowUnknownElement,
        place: "window.elements, window.picture: `under`",
        meaning: "no element of the window with this id is on the screen now",
        expected: "an `id` window.elements answered with",
        fix: "call window.elements without `under` and take an `id` from its answer",
    },
    About {
        code: ErrorCode::WindowNotSeen,
        place: "window.picture",
        meaning: "the window is minimized, hidden or covered whole: the system draws no frame of it, so there is no picture to take",
        expected: "a window at least a part of which is on the screen",
        fix: "call window.elements, which answers for a window nobody sees; for a picture ask the person to show the window",
    },
    About {
        code: ErrorCode::WindowNoPicture,
        place: "window.picture",
        meaning: "the system did not give the pixels of the frame, or the picture could not be written",
        expected: "a frame the graphics of this computer give back",
        fix: "call it again; if it fails again, call window.elements",
    },
    About {
        code: ErrorCode::PluginExists,
        place: "plugins.create: `id`",
        meaning: "the folder of the plugins already has a folder with this id",
        expected: "an id no global plugin has",
        fix: "choose another id, or edit the plugin that is there",
    },
    About {
        code: ErrorCode::ChangesNoGit,
        place: "every method that changes the configuration, changes.*",
        meaning: "no `git` 2.41.0 or newer that can write is found: methods that change files are refused, reading works",
        expected: "git 2.41.0 or newer",
        fix: "ask the person to install the developer tools (`xcode-select --install`) or git, or to set `git.path`",
    },
    About {
        code: ErrorCode::ChangesGitFailed,
        place: "the repository of the configuration",
        meaning: "`git` failed where it must not; its words are in the message",
        expected: "git that commits",
        fix: "read the message; nothing was rolled back halfway",
    },
    About {
        code: ErrorCode::ChangesGitTimeout,
        place: "the repository of the configuration",
        meaning: "`git` did not end in 10 s and was ended",
        expected: "git that answers",
        fix: "call again; a busy disk or a security agent may slow it down",
    },
    About {
        code: ErrorCode::ChangesBusy,
        place: "the repository of the configuration",
        meaning: "another process of WebCyclone changes the repository and did not finish in 10 s",
        expected: "the repository free",
        fix: "call again a little later",
    },
    About {
        code: ErrorCode::ChangesIndexLocked,
        place: "the repository of the configuration",
        meaning: "`index.lock` is there: a git of somebody else works in the repository, or one was killed; the message says how old it is",
        expected: "no index.lock",
        fix: "ask the person to remove the file if no git runs; WebCyclone does not remove it",
    },
    About {
        code: ErrorCode::ChangesInTheMiddle,
        place: "the repository of the configuration",
        meaning: "a merge, rebase, cherry-pick, revert or bisect of somebody else is not finished; reading works",
        expected: "no operation in the middle",
        fix: "ask the person to finish or abort it with the command the message names",
    },
    About {
        code: ErrorCode::ChangesBrokenRepository,
        place: "the repository of the configuration",
        meaning: "the repository cannot be read: HEAD or its objects are broken; nothing was written",
        expected: "a repository git reads",
        fix: "ask the person to move its directory away: the next change makes a new one, the files stay",
    },
    About {
        code: ErrorCode::ChangesForeignRepository,
        place: "the repository of the configuration",
        meaning: "the directory of the settings has a `.git` of the person: WebCyclone writes nothing into it",
        expected: "a directory of settings that is not a repository of the person",
        fix: "ask the person; their repository is theirs",
    },
    About {
        code: ErrorCode::ChangesNestedRepository,
        place: "changes.commit: `plugin`",
        meaning: "the folder of the plugin is a git repository of its own: its files cannot be in the repository of the configuration",
        expected: "a folder of a plugin without `.git`",
        fix: "commit it in its own repository; or remove its `.git`",
    },
    About {
        code: ErrorCode::ChangesOutside,
        place: "methods that change files of the configuration",
        meaning: "the file is a symbolic link out of the directory of the settings: a change there would not roll back; nothing was written",
        expected: "a file inside the directory of the settings",
        fix: "ask the person; links to their dotfiles stay theirs",
    },
    About {
        code: ErrorCode::ChangesNotConfiguration,
        place: "changes.commit: `paths`",
        meaning: "the path is not configuration: only `settings.toml`, `keymap.toml` and the folders of global plugins are",
        expected: "a path of the configuration, relative to the directory of the settings",
        fix: "name files of the configuration only",
    },
    About {
        code: ErrorCode::ChangesTooBig,
        place: "methods that change files of the configuration",
        meaning: "a file is bigger than 32 MiB, the limit of a change",
        expected: "smaller files",
        fix: "keep big data out of the folder of the plugin",
    },
    About {
        code: ErrorCode::ChangesNothing,
        place: "changes.commit",
        meaning: "nothing of the scope you named changed since the last commit; the message names files a person saved there",
        expected: "edits of the agent in the scope",
        fix: "check the paths; nothing has to be done when you changed nothing",
    },
    About {
        code: ErrorCode::ChangesUnknownChange,
        place: "changes.rollback: `change`, `since`",
        meaning: "no change has this id",
        expected: "an id from changes.list, at least 7 characters",
        fix: "call changes.list",
    },
    About {
        code: ErrorCode::ChangesNotRollable,
        place: "changes.rollback",
        meaning: "the change is not one an agent rolls back: edits found on the disk, the first snapshot",
        expected: "a change of the kind `agent` or `rollback`",
        fix: "roll back a change of an agent; found edits are the person's",
    },
    About {
        code: ErrorCode::ChangesAlreadyRolledBack,
        place: "changes.rollback",
        meaning: "the change is rolled back already; `rolled_back_by` in changes.list names the rollback",
        expected: "a change in force",
        fix: "roll back the rollback to bring it back",
    },
    About {
        code: ErrorCode::ChangesNothingToRollBack,
        place: "changes.rollback without `change`",
        meaning: "no change of an agent is in force",
        expected: "a change of an agent",
        fix: "nothing to do",
    },
    About {
        code: ErrorCode::ChangesRollbackConflict,
        place: "changes.rollback",
        meaning: "lines of the change were changed later: the rollback would take those along; nothing was written; the message names the paths and the later changes",
        expected: "a change whose lines nobody changed since",
        fix: "roll back the later changes first, or change the files yourself and commit them",
    },
    About {
        code: ErrorCode::ChangesChangedMeanwhile,
        place: "changes.rollback",
        meaning: "a file changed on the disk while the rollback wrote it; nothing was written",
        expected: "files that stay as they are for a moment",
        fix: "call again",
    },
    About {
        code: ErrorCode::RecordingAlreadyOn,
        place: "recording.start",
        meaning: "the plugin is being recorded in this project already",
        expected: "a plugin that is not being recorded",
        fix: "stop it with recording.stop first",
    },
    About {
        code: ErrorCode::RecordingNotOn,
        place: "recording.stop",
        meaning: "the plugin is not being recorded in this project",
        expected: "a plugin recording.start started",
        fix: "start a recording first",
    },
    About {
        code: ErrorCode::RecordingNotFound,
        place: "plugins.test: `recordings`",
        meaning: "the plugin has no recording with this name",
        expected: "a name from recording.list",
        fix: "call recording.list",
    },
    About {
        code: ErrorCode::RecordingInvalidName,
        place: "recording.start: `name`",
        meaning: "the name cannot be the name of the file of a recording",
        expected: "lowercase Latin letters, digits and dashes, a letter or a digit first, at most 64 characters",
        fix: "name the recording like `count-words`, or leave the name out",
    },
    About {
        code: ErrorCode::RecordingExists,
        place: "recording.start: `name`",
        meaning: "the plugin has a recording of this name: it is never written over",
        expected: "a name no recording of the plugin has (recording.list)",
        fix: "give the recording another name",
    },
    About {
        code: ErrorCode::RecordingUnwritable,
        place: "recording.stop",
        meaning: "the recording could not be written into the folder of the plugin; it is lost",
        expected: "a folder of the plugin that can be written",
        fix: "check the permissions and the free space of the disk, then record again",
    },
    About {
        code: ErrorCode::RecordingNone,
        place: "plugins.test",
        meaning: "the plugin has no recordings to replay",
        expected: "a plugin with recordings",
        fix: "record its calls with recording.start and recording.stop first",
    },
    About {
        code: ErrorCode::RecordingInvalid,
        place: "plugins.test: the file and line of the recording",
        meaning: "the recording cannot be replayed: not JSON, a call that is not of the contract, a value not of its type; nothing of it ran",
        expected: "a recording as WebCyclone writes it, with the values of the types of webcyclone.d.ts",
        fix: "correct the place the message names, or record the scenario again",
    },
    About {
        code: ErrorCode::RecordingOtherVersion,
        place: "plugins.test: the file of the recording",
        meaning: "the recording is of another format or of another contract than this application; nothing of it ran",
        expected: "a recording of the format and the contract of this application",
        fix: "record the scenario again",
    },
    About {
        code: ErrorCode::RecordingTooLarge,
        place: "plugins.test: the file of the recording",
        meaning: "the file is larger than a recording can be; it was not read",
        expected: "a recording of at most 8 MiB",
        fix: "record a shorter scenario",
    },
    About {
        code: ErrorCode::RecordingOutside,
        place: "plugins.test: the file of the recording",
        meaning: "the recording is a link, or its folder leads out of the folder of the plugin; it was not read",
        expected: "a file in `recordings/` of the folder of the plugin",
        fix: "put the recording itself into `recordings/` of the plugin",
    },
    About {
        code: ErrorCode::RecordingTooMany,
        place: "plugins.test: `recordings`",
        meaning: "more recordings, or more bytes of them, than one call replays; nothing was replayed",
        expected: "at most 32 recordings and 32 MiB of them at a time",
        fix: "name fewer recordings with `recordings`",
    },
];

/// What the reference says about `code`, when it is a code of the control API.
pub fn about(code: ErrorCode) -> Option<&'static About> {
    ABOUT.iter().find(|about| about.code == code)
}
