//! What an agent may not do, in one place for every face (AG-5). The socket, `ctl` and the bridge of MCP are all
//! clients of the socket: the server asks [`allow`] before every method, so a new face or a program of its own
//! passes here too.
//!
//! What `commands.execute` refuses (step 5, docs/decisions/0097) is data here as well: [`CLOSED`] — a row per command
//! with its code, why, and what to do instead: the commands only a person runs (`core::PERSON_ONLY_COMMANDS`, a test
//! compares the lists), the clipboard, the windows where a person chooses, types or confirms —, the answers of
//! confirmations and the commands that ask about unsaved documents ([`closed`]). The server refuses the rows before a
//! handler runs ([`check_input`]); the handler and the core, for what a plugin runs in a call an agent started, ask
//! [`may_execute`] with what they know of the project. [`CLOSED_SETTINGS`]: the settings only a person changes.
//!
//! What is not in the table cannot be called at all, and the table cannot get a method that grants a permission,
//! trusts a project, turns on a plugin a person turned off, answers a question of a person, reads a secret or the
//! clipboard without it being seen. [`table_problems`] checks:
//!
//! 1. Every method names what it reads or what it changes from the closed lists `table::Source` and
//!    `table::Effect`. Neither has those things: a method that needs one cannot be described honestly, and a new
//!    variant of either is a decision of the owner (the test `ag5_the_closed_lists_are_the_ones_the_owner_allowed`
//!    names every variant and fails on a new one).
//! 2. The words of the method itself: neither the name nor any property of the input of a method that acts, nor the
//!    name or any property of the answer of a method that reads, speaks of those things.

use serde_json::Value;
use webcyclone_core::{EXTERNAL_TOOL, ErrorCode, QUICK_LIST, api::errors::ApiError};

use crate::{
    handler::Input,
    methods::{
        commands::CommandsExecuteInput, settings::SettingsResetInput, settings::SettingsSetInput,
    },
    table::{Kind, Method},
};

/// May this call run `method`? In `--safe-mode` only the methods that read (decision of the owner 0089).
pub fn allow(method: &Method, safe_mode: bool) -> Result<(), ApiError> {
    if safe_mode && !method.kind.is_read() {
        return Err(ErrorCode::ControlSafeMode.error(
            format!("method {}", method.name),
            "WebCyclone runs with --safe-mode: the control API only reads",
            "a method that reads",
            "ask the person to start WebCyclone without --safe-mode",
        ));
    }
    Ok(())
}

/// Words of what an agent never does through the API (AG-5): in the name or the input of a method that acts. The
/// last four are the consents of a port to Rust (AG-13, docs/decisions/0124): only a person allows the download of
/// the compiler, or anything installed on the computer, in WebCyclone.
const CLOSED_ACTS: [&str; 16] = [
    "permission",
    "grant",
    "revoke",
    "trust",
    "enable",
    "disable",
    "secret",
    "clipboard",
    "confirm",
    "answer",
    "password",
    "token",
    "allow",
    "consent",
    "download",
    "install",
];

/// Words of what an agent never reads: in the name or the answer of a method that reads.
const CLOSED_READS: [&str; 4] = ["secret", "clipboard", "password", "token"];

/// What is wrong in `methods` for AG-5: one line per problem, empty when nothing.
pub fn table_problems<'a>(methods: impl IntoIterator<Item = &'a Method>) -> Vec<String> {
    let mut problems = Vec::new();
    for method in methods {
        let name = method.name;
        let (words, schema, part): (&[&str], Value, &str) = match method.kind {
            Kind::Read(sources) => {
                if sources.is_empty() {
                    problems.push(format!("{name}: reads, and names nothing it reads"));
                }
                (&CLOSED_READS, method.output_schema(), "answer")
            }
            Kind::Act(effects) => {
                if effects.is_empty() {
                    problems.push(format!("{name}: acts, and names nothing it changes"));
                }
                (&CLOSED_ACTS, method.input_schema(), "input")
            }
        };
        let mut said = vec![("name".to_owned(), name.to_owned())];
        properties(&schema, part, &mut said);
        for (place, word) in said {
            let lower = word.to_lowercase();
            if let Some(closed) = words.iter().find(|closed| lower.contains(*closed)) {
                problems.push(format!(
                    "{name}: {place} `{word}` speaks of `{closed}`, which is closed to an agent (AG-5)"
                ));
            }
        }
    }
    problems
}

/// The names of the properties of a schema, at every depth, with where they are.
fn properties(schema: &Value, at: &str, found: &mut Vec<(String, String)>) {
    match schema {
        Value::Object(object) => {
            if let Some(Value::Object(named)) = object.get("properties") {
                for (key, value) in named {
                    let place = format!("{at}.{key}");
                    found.push((format!("property {place}"), key.clone()));
                    properties(value, &place, found);
                }
            }
            for (key, value) in object {
                if key != "properties" {
                    properties(value, at, found);
                }
            }
        }
        Value::Array(items) => {
            for item in items {
                properties(item, at, found);
            }
        }
        _ => {}
    }
}

/// Why `commands.execute` refuses a command, and what an agent does instead (AG-5, docs/decisions/0097).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Closed {
    pub command: &'static str,
    /// `control.person-only`, `control.clipboard` or `dialogs.not-asked`.
    pub code: ErrorCode,
    /// What the command does, after "the command".
    pub why: &'static str,
    /// What an agent does instead.
    pub instead: &'static str,
}

const fn person(command: &'static str, why: &'static str, instead: &'static str) -> Closed {
    Closed {
        command,
        code: ErrorCode::ControlPersonOnly,
        why,
        instead,
    }
}

const fn clipboard(command: &'static str) -> Closed {
    Closed {
        command,
        code: ErrorCode::ControlClipboard,
        why: "reads or writes the clipboard of the system",
        instead: "change texts in the files, or with the commands of the editor that do not use the clipboard",
    }
}

const fn asks(command: &'static str, why: &'static str, instead: &'static str) -> Closed {
    Closed {
        command,
        code: ErrorCode::DialogsNotAsked,
        why,
        instead,
    }
}

const ASK: &str = "ask the person to do it in WebCyclone";
const CHOOSE: &str = "opens a list where a person chooses";
const TRY_IT_YOURSELF: &str = "try the regular expression yourself";
const TYPE: &str = "opens a field where a person types";
const DO_IT_YOURSELF: &str = "you are an agent: do it yourself, or ask the person";
const SENDS_A_REQUEST: &str = "sends a request with the values and the secrets of the person";
const SEND_IT_YOURSELF: &str = "run `curl` yourself, or ask the person to send the request";
const SENDS: &str = "sends commits to the server, where other people see them";
/// The working trees (G26).
const ANOTHER_PROJECT: &str = "opens a window with another project in front of the person";
const MAKE_A_TREE: &str =
    "run `git worktree list` or `git worktree add` in the directory of the project";
/// Tags (G46).
const MAKE_A_TAG: &str = "git.make-tag with `tag`, `commit` and `text`, the message or nothing";
const SENDS_A_TAG: &str = "sends a tag to the server, where other people see it";
const TAGS_OF_THE_SERVER: &str = "tell the person that the tag is ready to be pushed";
const GOES_ON_THE_SERVER: &str = "asks the person to confirm that a tag goes on the server";
const SHOW_THE_PUSH: &str = "git.push, which shows the window where the person sends the commits";
const REMOTE_ADDRESS: &str = "changes where the commits of the person go";
const LOOK_AT_THE_REMOTES: &str = "run `git remote -v` in the directory of the project";
const OF_THE_WINDOW: &str = "says what the person did in the window";
const ANSWERS_FOR: &str = "answers a question that WebCyclone asked the person";
const ADD_IT_YOURSELF: &str = "run `git add` or `git rm --cached` in the directory of the project";
const OTHER_REPOSITORY: &str = "changes which repository the person works with";
const ANY_DIRECTORY: &str = "run `git` in the directory of the repository";
const FILTER_THE_REVIEWS: &str = "git.reviews-filter with `by`, which is state, author, assignee, reviewer or label, and `value`";
const OTHERS_SEE: &str = "changes a merge request on the server, where other people see it";
const NEW_SET: &str = "git.review-new-set with `what`, which is source, target, assignees, reviewers, labels or template, and `value`";
const CHANGES_AN_ISSUE: &str =
    "may change the state of an issue on the server, where other people see it";
const SET_A_TASK: &str = "git.task-set with `what`, which is from or step, and `value`";
const ACCOUNTS: &str = "changes the accounts of the person on the servers with merge requests";
const IN_THE_TERMINAL: &str = "run the program yourself and look through what it writes";
/// The commands of the plugin `tests`: an agent has the terminal, where it reads the output too.
const RUNS_TESTS: &str = "runs the tests of the project in the window of the person";
const RUN_THE_TESTS: &str = "run the tests yourself, with the framework that package.json names";
const RUN_IT_YOURSELF: &str =
    "run the program yourself, or ask the person for what needs a terminal";
const BROWSER: &str = "opens a page in the browser of the person";
const GIVE_THE_ADDRESS: &str = "tell the person the address of the page";
const MARKS: &str = "changes the bookmarks of the person";
const CHECKS: &str = "changes what is looked at before the commits of a person";
const A_FILE_OF_YOUR_OWN: &str = "write a file where you need it and show it with editor.open-file";
const LAYOUTS: &str = "changes the layouts of the tool windows the person made";
const BY_THE_PANEL: &str = "replaces what a person typed in the panel of the search";

/// The menus, the title bar and the quick lists of the person (U57).
const THE_TOOLBAR: &str = "settings.set of `ui.toolbar-items`";
const THE_MENUS: &str = "settings.set of `ui.added-menu-items`";
const THE_HIDDEN_ITEMS: &str = "settings.set of `ui.hidden-menu-items`";
const THE_QUICK_LISTS: &str = "settings.set of `ui.quick-lists`";

/// What the commands of the runs do.
const RUNS_A_PROGRAM: &str = "runs a program of the project in the window of the person";

/// What Inspect Code does.
const RUNS_A_LINTER: &str = "runs the linters of the project in the window of the person";
const CHECK_THE_FILES: &str = "call code.check with the files: the person is asked first";

/// What changes the project or starts a program of it: an agent does it with a yes of the person each time (the decision
/// of the owner of 2026-12-26, docs/decisions/0212), by a method that asks, never by a command that does not.
const CHANGES_THE_TEXT: &str = "changes the text in front of the person without asking them";
const EDIT_THE_FILE: &str = "edit the file yourself";
const FORMAT_THE_FILES: &str = "call code.format with the files: the person is asked first";
const MAKES_FILES: &str = "makes files in the project without asking the person";
const MAKE_IT_YOURSELF: &str = "make the file or the directory yourself";
const COPY_IT_YOURSELF: &str = "copy the file yourself";
const OF_THE_PROJECT: &str =
    "writes the settings of the project, which everybody who works on it has";
const ASK_TO_START_IT: &str =
    "call the method runs.start with the `name` of a configuration: the person is asked first";
const RUNS_THE_COMPILER: &str = "runs the compiler over the whole project";
const CHANGES_THE_TREE: &str = "changes the files or the branch of the person without asking them";
const MERGES: &str = "changes the merge of a file that the person works on";
const COMMITS: &str = "commits what the person prepared and runs the hooks of the repository";
const DELETES_A_BRANCH: &str = "deletes a branch without asking the person";
const NAME_THE_MERGED: &str = "tell the person which branches `git branch --merged` names";

/// What the commands of the debugger do.
const BREAKPOINTS: &str = "changes the breakpoints of the person";
const DEBUGS: &str = "works with the program that the person debugs";
const WATCHES: &str = "changes the watches of the person";

/// The commands closed to an agent, a row each (docs/decisions/0097, section 2):
///
/// - only a person runs them: every command of `core::PERSON_ONLY_COMMANDS` (a test compares the two lists, so a
///   new one in the core without its row here fails);
/// - the clipboard of the system;
/// - a window of the core or of a built-in plugin where a person chooses, types or confirms: nothing is chosen or
///   confirmed for the person, and no question jumps up in front of them because of an agent;
/// - what changes the text or the files of the project, its branch or its commits, starts a program of it or downloads
///   one: the methods `code.*`, `runs.start` and `tests.run` do it after a question to the person.
///
/// The answers of confirmations, which plugins contribute, are closed as well ([`closed`]); so are the commands that
/// ask about unsaved documents while one is open ([`WHEN_UNSAVED`]).
pub const CLOSED: &[Closed] = &[
    // Only a person (core::PERSON_ONLY_COMMANDS: 0078, 0081, 0084, 0094, 0095, 0111, 0127, 0130).
    person(
        "app.plugin-permissions",
        "shows the question about the permissions of a plugin, which only a person answers",
        "tell the person what the plugin asks for: plugins.list says `waits-for-permissions`",
    ),
    person(
        "app.revoke-plugin-permissions",
        "takes back what a person allowed a plugin",
        ASK,
    ),
    person(
        "app.trust-project",
        "asks the person to trust the project",
        ASK,
    ),
    person(
        "plugins.reload",
        "is the button Reload of the window Plugins",
        "call the method plugins.reload",
    ),
    person("plugins.disable", "turns a plugin off", ASK),
    person("plugins.enable", "turns a plugin on", ASK),
    person(
        "plugins.freeze",
        "is the button Freeze of the window Plugins",
        "call the method plugins.freeze: its change rolls back",
    ),
    person(
        "plugins.unfreeze",
        "asks the person to unfreeze a plugin",
        "call the method plugins.unfreeze: its change rolls back",
    ),
    person(
        "plugins.unfreeze-confirmed",
        "is the answer of the question of Unfreeze",
        "call the method plugins.unfreeze",
    ),
    person(
        "plugins.review-permissions",
        "shows the question about the permissions of a plugin",
        "read them in plugins.list",
    ),
    person(
        "plugins.revoke-permissions",
        "takes back what a person allowed a plugin",
        ASK,
    ),
    person(
        "plugins.revoke-confirmed",
        "is the answer of the question of Revoke",
        ASK,
    ),
    person(
        "plugins.show-folder",
        "opens the folder of a plugin in the system",
        "plugins.list gives the folder",
    ),
    person(
        "app.install-plugin",
        "asks the person for a folder and installs the plugin in it",
        "plugins.create makes a new plugin; ask the person to install one that is there",
    ),
    person("plugins.remove", "asks the person to remove a plugin", ASK),
    person(
        "plugins.remove-confirmed",
        "is the answer of the question of Remove",
        ASK,
    ),
    person(
        "app.remove-plugin",
        "moves the folder of a plugin to the Trash",
        ASK,
    ),
    person(
        "app.roll-back-agent-change",
        "rolls back as the person",
        "call changes.rollback",
    ),
    person(
        "app.undo-agent-changes",
        "rolls back as the person",
        "call changes.rollback with `since`",
    ),
    person(
        "app.redo-agent-changes",
        "rolls back a rollback of the person",
        "call changes.rollback with the change of a rollback of an agent",
    ),
    person(
        "plugins.record",
        "is the command Record of a person",
        "call recording.start",
    ),
    person(
        "plugins.stop-recording",
        "is the command Stop Recording of a person",
        "call recording.stop",
    ),
    person(
        "agent.start-claude-code",
        "starts Claude Code, a program, in a tab of the terminal: an agent would start another agent",
        "you are connected already; ask the person if another session is needed",
    ),
    person(
        "agent.open-claude-code",
        "starts Claude Code, or takes the focus of the person to it",
        "you are connected already; ask the person if another session is needed",
    ),
    person(
        "agent.insert-reference",
        "writes into the prompt of Claude Code, where a person writes",
        "documents.list says which file and lines the person is at",
    ),
    // The message of a commit (L36).
    person(
        "git.write-commit-message",
        "asks an agent something in the name of the person",
        DO_IT_YOURSELF,
    ),
    // The other agents (L39).
    person("agent.start-an-agent", CHOOSE, DO_IT_YOURSELF),
    person(
        "agent.start-other",
        "starts an agent, a program, in a tab of the terminal",
        DO_IT_YOURSELF,
    ),
    person(
        "app.copy-mcp-settings",
        "writes the clipboard of the system",
        "docs.get with port.md says how an agent is connected",
    ),
    // The answers to the edits of Claude Code (L11).
    person(
        "app.accept-agent-edit",
        "answers a question of an agent as the person",
        ASK,
    ),
    person(
        "app.reject-agent-edit",
        "answers a question of an agent as the person",
        ASK,
    ),
    person("app.reject-agent-edit-with", TYPE, ASK),
    person(
        "app.reject-agent-edit-saying",
        "answers a question of an agent as the person",
        ASK,
    ),
    // The window with the sessions of Claude Code (L38).
    person(
        "agent.open-session",
        "starts Claude Code, or takes the focus of the person to it",
        "you are connected already; ask the person if another session is needed",
    ),
    person(
        "agent.forget-session",
        "is about the list of the person",
        ASK,
    ),
    // A session in a new worktree (L38).
    person("agent.start-in-worktree", TYPE, DO_IT_YOURSELF),
    person(
        "agent.begin-in-directory",
        "starts Claude Code, a program, in a tab of the terminal: an agent would start another agent",
        DO_IT_YOURSELF,
    ),
    person("git.new-worktree-for-an-agent", TYPE, DO_IT_YOURSELF),
    // The requests of a person about the code (L35).
    person("agent.actions", CHOOSE, DO_IT_YOURSELF),
    person(
        "agent.ask",
        "asks an agent something in the name of the person",
        DO_IT_YOURSELF,
    ),
    person(
        "agent.fix-problem",
        "asks an agent something in the name of the person",
        DO_IT_YOURSELF,
    ),
    person(
        "agent.explain-output",
        "asks an agent something in the name of the person",
        DO_IT_YOURSELF,
    ),
    person(
        "terminal.explain-with-ai",
        "asks an agent something in the name of the person",
        DO_IT_YOURSELF,
    ),
    // The notes of the person about the changes (L37).
    person(
        "agent.tell",
        "asks an agent something in the name of the person",
        DO_IT_YOURSELF,
    ),
    person(
        "git.send-notes-to-the-agent",
        "asks an agent something in the name of the person",
        DO_IT_YOURSELF,
    ),
    // The edit of the code where it stands (L34).
    person("agent.edit-here", TYPE, DO_IT_YOURSELF),
    person(
        "agent.edit-here-as",
        "asks an agent something in the name of the person",
        DO_IT_YOURSELF,
    ),
    person(
        "agent.accept-edit",
        "answers a question of an agent as the person",
        ASK,
    ),
    person(
        "agent.discard-edit",
        "answers a question of an agent as the person",
        ASK,
    ),
    person("agent.ask-for-the-edit-again", TYPE, DO_IT_YOURSELF),
    person(
        "agent.stop-edit",
        "stops what the person asked an agent for",
        ASK,
    ),
    person(
        "app.download-rust-compiler",
        "asks the person to allow the download of the compiler of Rust, which only a person allows",
        "ask the person to allow the download of the compiler of Rust in WebCyclone",
    ),
    person(
        "app.create-launcher",
        "puts the command `webcyclone` into a directory where the shell of the person looks for programs",
        "ask the person to choose Create Command-Line Launcher in WebCyclone",
    ),
    person(
        "plugins.port",
        "is Port Plugin to Rust of the window Plugins and of Find Action: it starts Claude Code with the task of the port",
        "call the method plugins.port: you get the task, and its change rolls back",
    ),
    person(
        "app.port-plugin",
        "begins the port of a plugin for the person and starts Claude Code with its task in the terminal",
        "call the method plugins.port: you get the task, and its change rolls back",
    ),
    person(
        "plugins.turn-on-rust",
        "is the button Turn On the Rust Version of the window Plugins: what it writes into the folder is the person's",
        "call the method plugins.port-activate: it answers what the gate found, and its change rolls back",
    ),
    person(
        "app.port-activate-plugin",
        "turns the version in Rust of a plugin on for the person, who is told what became of it",
        "call the method plugins.port-activate: it answers what the gate found, and its change rolls back",
    ),
    // The files of the project that go or move (UI-23, docs/decisions/0147).
    person(
        "editor.move-file",
        "moves or renames a file or a directory of the project, which only a person decides",
        "ask the person to move it in the window Project",
    ),
    person(
        "editor.rename-symbol",
        "gives what the code declares another name in all the project, as the dialog Rename of a person says",
        "edit the files yourself",
    ),
    person(
        "editor.rename-file",
        "asks the person for a new name of a file or a directory of the project",
        "ask the person to rename it in the window Project",
    ),
    person(
        "editor.move",
        "asks the person where a file or a directory of the project goes",
        "ask the person to move it in the window Project",
    ),
    person(
        "editor.do-refactor",
        "is the button of the preview of a refactoring that a person looks at",
        "edit the files yourself",
    ),
    person(
        "editor.cancel-refactoring",
        "is the button of the preview of a refactoring that a person looks at",
        "leave the preview to the person",
    ),
    person(
        "editor.delete-file",
        "asks the person whether to move a file or a directory of the project to the Trash",
        "ask the person to delete it in the window Project",
    ),
    person(
        "scratches.rename-as",
        "gives a scratch file of the person another name",
        ASK,
    ),
    person(
        "scratches.move-as",
        "makes a scratch file of the person a file of the project",
        ASK,
    ),
    person(
        "scratches.delete",
        "asks the person whether to move a scratch file to the Trash",
        ASK,
    ),
    person(
        "file-templates.delete",
        "asks the person whether to move a template of theirs to the Trash",
        ASK,
    ),
    person(
        "local-history.revert",
        "writes over the files of the project with what they were",
        "write the text you want into the file",
    ),
    person(
        "local-history.undo-change",
        "writes over the files of the project with what they were",
        "write the text you want into the file",
    ),
    person(
        "local-history.undo-turn",
        "writes over the files of the project with what they were",
        "write the text you want into the file",
    ),
    person(
        "local-history.do-revert",
        "is the button of a question to the person",
        ASK,
    ),
    person(
        "local-history.clear",
        "asks the person whether to delete what the files were",
        ASK,
    ),
    person(
        "local-history.do-clear",
        "is the button of a question to the person",
        ASK,
    ),
    person(
        "editor.safe-delete",
        "asks the person whether to delete what the code declares at the caret",
        "edit the files yourself",
    ),
    person(
        "navigation.structure-safe-delete",
        "asks the person whether to delete the symbol of a row",
        "edit the files yourself",
    ),
    person(
        "editor.safe-delete-file",
        "asks the person whether to delete a file or a directory of the project that nothing uses",
        "ask the person to delete it in the window Project",
    ),
    person(
        "editor.delete-symbol",
        "deletes what the code declares, as the dialog Safe Delete of a person says",
        "edit the files yourself",
    ),
    person(
        "editor.change-export",
        "makes a default export a named one or back in all the project, as Refactor This of a person says",
        "edit the files yourself",
    ),
    person(
        "editor.change-parameters",
        "makes one object of the parameters of a function in all of its calls, as Refactor This of a person says",
        "edit the files yourself",
    ),
    person(
        "editor.change-function",
        "gives a function another signature and its calls other arguments, as the dialog Change Signature of a person says",
        "edit the files yourself",
    ),
    person(
        "editor.extract-class-interface",
        "extracts an interface of a class and puts it where the class stood in all the project, as the dialog Extract Interface of a person says",
        "edit the files yourself",
    ),
    person(
        "editor.move-declarations",
        "moves what a file declares to another file and corrects the imports of the project, as the dialog Move of a person says",
        "edit the files yourself",
    ),
    person(
        "project-tree.cut",
        "is Cut of the window Project: Paste moves what it took",
        "ask the person to move it in the window Project",
    ),
    person(
        "project-tree.paste",
        "is Paste of the window Project: it moves what Cut took",
        COPY_IT_YOURSELF,
    ),
    person(
        "project-tree.paste-as",
        "is the answer of the field of a name of Paste",
        COPY_IT_YOURSELF,
    ),
    person(
        "editor.paste-files",
        "copies the files that the person has on the clipboard into the project, from any place of the disk",
        COPY_IT_YOURSELF,
    ),
    person(
        "editor.paste-file-as",
        "is the answer of the field of a name of Paste, for a file of any place of the disk",
        COPY_IT_YOURSELF,
    ),
    person(
        "project-tree.rename",
        "asks the person for a new name of a file or a directory of the project",
        "ask the person to rename it in the window Project",
    ),
    person(
        "project-tree.move",
        "asks the person where a file or a directory of the project goes",
        "ask the person to move it in the window Project",
    ),
    person(
        "project-tree.delete",
        "is Delete… of the window Project: it asks the person whether to delete",
        "ask the person to delete it in the window Project",
    ),
    person(
        "project-tree.safe-delete",
        "is Safe Delete… of the window Project: it asks the person whether to delete",
        "ask the person to delete it in the window Project",
    ),
    // The clipboard.
    clipboard("project-tree.copy"),
    clipboard("project-tree.copy-path"),
    clipboard("project-tree.copy-relative-path"),
    clipboard("editor.cut"),
    clipboard("editor.copy"),
    clipboard("editor.paste"),
    clipboard("terminal.copy"),
    clipboard("terminal.paste"),
    clipboard("terminal.copy-output"),
    clipboard("terminal.copy-command"),
    clipboard("terminal.analyze-stack-trace"),
    // What is selected in the console of the window Git (UI-25, docs/decisions/0150).
    clipboard("git.console-copy"),
    // The path of a file and the id of a commit of the log of the window Git (UI-26, docs/decisions/0151).
    clipboard("git.log-copy-path"),
    clipboard("git.log-copy-revision"),
    clipboard("git.copy-selected-path"),
    clipboard("git.copy-selected-relative-path"),
    clipboard("git.copy-as-patch"),
    clipboard("git.copy-patch-of-file"),
    clipboard("git.copy-patch-of-commit"),
    clipboard("git.apply-patch-from-clipboard"),
    // What is compared with the clipboard (U19, docs/decisions/0193).
    clipboard("git.compare-with-clipboard"),
    clipboard("git.diff-paste"),
    // The pages on GitLab and GitHub (G31, docs/decisions/0199).
    clipboard("git.copy-hosting-link"),
    clipboard("git.log-copy-link"),
    asks("git.open-on-hosting", BROWSER, GIVE_THE_ADDRESS),
    asks("git.open-issue-of-revision", BROWSER, GIVE_THE_ADDRESS),
    asks("git.open-revision-in-browser", BROWSER, GIVE_THE_ADDRESS),
    asks("git.log-view-in-browser", BROWSER, GIVE_THE_ADDRESS),
    // The tests of the project in the window of the person (docs/decisions/0204).
    // What the person runs (docs/decisions/0201).
    asks("runs.run", RUNS_A_PROGRAM, RUN_IT_YOURSELF),
    asks("runs.debug", RUNS_A_PROGRAM, RUN_IT_YOURSELF),
    asks("runs.start", RUNS_A_PROGRAM, RUN_IT_YOURSELF),
    asks("runs.rerun", RUNS_A_PROGRAM, RUN_IT_YOURSELF),
    asks("runs.run-at-caret", RUNS_A_PROGRAM, RUN_IT_YOURSELF),
    asks("runs.debug-at-caret", RUNS_A_PROGRAM, RUN_IT_YOURSELF),
    asks("runs.cover-at-caret", RUNS_A_PROGRAM, RUN_IT_YOURSELF),
    asks("runs.run-row", RUNS_A_PROGRAM, RUN_IT_YOURSELF),
    asks("runs.debug-row", RUNS_A_PROGRAM, RUN_IT_YOURSELF),
    asks("runs.cover-row", RUNS_A_PROGRAM, RUN_IT_YOURSELF),
    asks("runs.stop", "ends a program that the person runs", ASK),
    asks(
        "runs.edit-configurations",
        TYPE,
        "write a file into `.webcyclone/runs` of the project",
    ),
    asks(
        "runs.modify-at-caret",
        TYPE,
        "write a file into `.webcyclone/runs` of the project",
    ),
    asks(
        "runs.modify-row",
        TYPE,
        "write a file into `.webcyclone/runs` of the project",
    ),
    asks("runs.run-anything", CHOOSE, RUN_IT_YOURSELF),
    asks("runs.run-script", RUNS_A_PROGRAM, RUN_IT_YOURSELF),
    asks("runs.run-line", RUNS_A_PROGRAM, RUN_IT_YOURSELF),
    asks("runs.choose-and-run", CHOOSE, RUN_IT_YOURSELF),
    asks("runs.choose-and-debug", CHOOSE, RUN_IT_YOURSELF),
    asks("runs.show-running", CHOOSE, ASK),
    asks("runs.choose-runtime", CHOOSE, ASK),
    asks(
        "runs.use-runtime",
        "says which program runs the files of the person",
        ASK,
    ),
    asks(
        "runs.use-manager",
        "says which program runs the scripts of the person",
        ASK,
    ),
    asks("service-tree.start", RUNS_A_PROGRAM, RUN_IT_YOURSELF),
    asks("service-tree.debug", RUNS_A_PROGRAM, RUN_IT_YOURSELF),
    asks("service-tree.restart", RUNS_A_PROGRAM, RUN_IT_YOURSELF),
    asks(
        "service-tree.stop",
        "ends a program that the person runs",
        ASK,
    ),
    asks(
        "service-tree.edit-configuration",
        TYPE,
        "write a file into `.webcyclone/runs` of the project",
    ),
    asks("tests.run-at-caret", RUNS_TESTS, RUN_THE_TESTS),
    asks("tests.run-file", RUNS_TESTS, RUN_THE_TESTS),
    asks("tests.run-all", RUNS_TESTS, RUN_THE_TESTS),
    asks("tests.cover-at-caret", RUNS_TESTS, RUN_THE_TESTS),
    asks("tests.rerun", RUNS_TESTS, RUN_THE_TESTS),
    asks("tests.rerun-failed", RUNS_TESTS, RUN_THE_TESTS),
    asks("tests.rerun-selected", RUNS_TESTS, RUN_THE_TESTS),
    asks("tests.debug-at-caret", RUNS_TESTS, RUN_THE_TESTS),
    asks("tests.debug-failed", RUNS_TESTS, RUN_THE_TESTS),
    asks("tests.debug-selected", RUNS_TESTS, RUN_THE_TESTS),
    asks("tests.update-snapshots", RUNS_TESTS, RUN_THE_TESTS),
    asks("tests.toggle-auto-test", RUNS_TESTS, RUN_THE_TESTS),
    asks("tests.show-report", "opens the browser of the person", ASK),
    asks("tests.show-trace", "opens the browser of the person", ASK),
    asks("tests.stop", "stops the tests that the person runs", ASK),
    // The bar of the search in the output of the terminal (U4, docs/decisions/0190): the next match opens it too.
    asks("terminal.find", TYPE, IN_THE_TERMINAL),
    asks("terminal.find-next", TYPE, IN_THE_TERMINAL),
    asks("terminal.find-previous", TYPE, IN_THE_TERMINAL),
    asks(
        "terminal.rename-tab",
        TYPE,
        "terminal.rename-tab-to with `text`, the name",
    ),
    // The list at the cursor of the shell (U29).
    asks("terminal.complete", CHOOSE, RUN_IT_YOURSELF),
    // A new tab with another shell or with `ssh` (U55): the list, the field for a server, and what they start.
    asks("terminal.new-predefined-session", CHOOSE, RUN_IT_YOURSELF),
    asks("terminal.start-ssh-session", TYPE, RUN_IT_YOURSELF),
    person(
        "terminal.new-shell-session",
        "starts the program it is given in a tab of the terminal",
        RUN_IT_YOURSELF,
    ),
    person(
        "terminal.new-ssh-session",
        "connects to a server with the keys of the person",
        RUN_IT_YOURSELF,
    ),
    // Of the plugin that ran a program there (L10).
    person(
        "terminal.show-run",
        "takes the focus of the person to a program",
        IN_THE_TERMINAL,
    ),
    person(
        "terminal.type-into-run",
        "writes to a program that the person works with",
        RUN_IT_YOURSELF,
    ),
    // A window for a person.
    asks(
        "ui.find-action",
        CHOOSE,
        "find the command in commands.list (its `id`, `title` and `available`) and run it with commands.execute",
    ),
    asks(
        "ui.search-everywhere",
        TYPE,
        "read the files of the project yourself; editor.open-file opens one. To see what a search source of a \
         third-party plugin gives Search Everywhere, and what each result opens, call search.results",
    ),
    asks(
        "ui.go-to-file",
        TYPE,
        "editor.open-file with `path` opens a file",
    ),
    asks(
        "ui.go-to-class",
        TYPE,
        "read the files of the project yourself; editor.open-file with `line` opens one at a place",
    ),
    asks(
        "ui.go-to-symbol",
        TYPE,
        "read the files of the project yourself; editor.open-file with `line` opens one at a place",
    ),
    asks(
        "ui.go-to-text",
        TYPE,
        "read the files of the project yourself; editor.open-file with `line` opens one at a place",
    ),
    asks(
        "ui.find-in-files",
        TYPE,
        "read the files of the project yourself. To see what a search source of a third-party plugin of the kind \
         `text` gives Find in Files, call search.results with its options",
    ),
    asks(
        "navigation.recent-files",
        CHOOSE,
        "documents.list names the open documents; editor.open-file opens one",
    ),
    asks(
        "navigation.recently-changed-files",
        CHOOSE,
        "documents.list names the open documents; editor.open-file opens one",
    ),
    asks(
        "navigation.recent-locations",
        CHOOSE,
        "read the files yourself; editor.open-file with `line` opens one at a place",
    ),
    asks(
        "navigation.switcher",
        CHOOSE,
        "documents.list names the open documents; editor.open-file opens one",
    ),
    asks(
        "navigation.file-structure",
        CHOOSE,
        "read the file yourself; editor.open-file with `line` opens it at a place",
    ),
    asks(
        "navigation.structure-view-options",
        CHOOSE,
        "read the file yourself: the menu sorts what a person sees in the window Structure",
    ),
    asks(
        "navigation.structure-rename",
        "opens a field where a person types the new name",
        "edit the files yourself",
    ),
    asks(
        "navigation.structure-refactor-this",
        "opens the list of the refactorings, in which a person chooses one",
        "edit the files yourself",
    ),
    asks("navigation.structure-toggle-bookmark", MARKS, ASK),
    asks("navigation.structure-run", RUNS_TESTS, RUN_THE_TESTS),
    asks(
        "navigation.select-in",
        CHOOSE,
        "project-tree.select-path with `path` shows a file in the tree",
    ),
    // The bookmarks of the person (docs/decisions/0185).
    asks(
        "bookmarks.show",
        CHOOSE,
        "editor.open-file with `line` opens a file at a place",
    ),
    asks("bookmarks.toggle-with-mnemonic", CHOOSE, ASK),
    asks("bookmarks.move-to", CHOOSE, ASK),
    asks("bookmarks.edit-description", TYPE, ASK),
    asks("bookmarks.new-list", TYPE, ASK),
    asks("bookmarks.toggle", MARKS, ASK),
    asks("bookmarks.toggle-row", MARKS, ASK),
    asks("bookmarks.open-tabs", TYPE, ASK),
    asks("bookmarks.open-tabs-as", MARKS, ASK),
    asks("bookmarks.toggle-0", MARKS, ASK),
    asks("bookmarks.toggle-1", MARKS, ASK),
    asks("bookmarks.toggle-2", MARKS, ASK),
    asks("bookmarks.toggle-3", MARKS, ASK),
    asks("bookmarks.toggle-4", MARKS, ASK),
    asks("bookmarks.toggle-5", MARKS, ASK),
    asks("bookmarks.toggle-6", MARKS, ASK),
    asks("bookmarks.toggle-7", MARKS, ASK),
    asks("bookmarks.toggle-8", MARKS, ASK),
    asks("bookmarks.toggle-9", MARKS, ASK),
    asks("bookmarks.delete", MARKS, ASK),
    asks("bookmarks.make-default", MARKS, ASK),
    asks("bookmarks.move-up", MARKS, ASK),
    asks("bookmarks.move-down", MARKS, ASK),
    asks("bookmarks.sort", MARKS, ASK),
    asks("bookmarks.group-by-file", MARKS, ASK),
    asks("bookmarks.describe-as", MARKS, ASK),
    asks("bookmarks.add-list-as", MARKS, ASK),
    asks("bookmarks.rename-list-as", MARKS, ASK),
    asks("bookmarks.move-to-list", MARKS, ASK),
    // The breakpoints of the person and the program that they debug (docs/decisions/0203).
    asks("debugger.toggle-breakpoint", BREAKPOINTS, ASK),
    asks("debugger.toggle-temporary-breakpoint", BREAKPOINTS, ASK),
    asks("debugger.toggle-breakpoint-enabled", BREAKPOINTS, ASK),
    asks("debugger.add-conditional-breakpoint", TYPE, ASK),
    asks("debugger.add-logging-breakpoint", TYPE, ASK),
    asks("debugger.breakpoints", BREAKPOINTS, ASK),
    asks("debugger.restore-breakpoint", BREAKPOINTS, ASK),
    asks("debugger.mute-breakpoints", BREAKPOINTS, ASK),
    asks("debugger.remove-all-breakpoints", BREAKPOINTS, ASK),
    asks("debugger.remove-breakpoints-in-file", BREAKPOINTS, ASK),
    asks("debugger.set-condition", BREAKPOINTS, ASK),
    asks("debugger.set-expression", BREAKPOINTS, ASK),
    asks("debugger.set-value", TYPE, ASK),
    asks("debugger.set-value-to", DEBUGS, ASK),
    asks("debugger.evaluate-expression", TYPE, ASK),
    asks("debugger.quick-evaluate", DEBUGS, ASK),
    asks("debugger.show-console", TYPE, ASK),
    asks("debugger.add-to-watches", WATCHES, ASK),
    asks("debugger.new-watch", TYPE, ASK),
    asks("debugger.add-inline-watch", TYPE, ASK),
    asks("debugger.edit-watch", TYPE, ASK),
    asks("debugger.set-watch", WATCHES, ASK),
    asks("debugger.remove-watch", WATCHES, ASK),
    asks("debugger.remove-all-watches", WATCHES, ASK),
    asks("debugger.move-watch-up", WATCHES, ASK),
    asks("debugger.move-watch-down", WATCHES, ASK),
    asks("debugger.pause-watches", WATCHES, ASK),
    clipboard("debugger.copy-value"),
    clipboard("debugger.copy-name"),
    asks("debugger.debug-file", DEBUGS, RUN_IT_YOURSELF),
    asks("debugger.attach-to-process", CHOOSE, ASK),
    asks("debugger.attach-to-another-port", TYPE, ASK),
    asks("debugger.attach-to", DEBUGS, ASK),
    asks("debugger.stop", DEBUGS, ASK),
    asks("debugger.resume", DEBUGS, ASK),
    asks("debugger.pause", DEBUGS, ASK),
    asks("debugger.step-over", DEBUGS, ASK),
    asks("debugger.step-into", DEBUGS, ASK),
    asks("debugger.step-out", DEBUGS, ASK),
    asks("debugger.smart-step-into", DEBUGS, ASK),
    asks("debugger.force-step-into", DEBUGS, ASK),
    asks("debugger.force-step-over", DEBUGS, ASK),
    asks("debugger.run-to-cursor", DEBUGS, ASK),
    asks("debugger.force-run-to-cursor", DEBUGS, ASK),
    // The scratch files of the person (docs/decisions/0193).
    asks("scratches.new", CHOOSE, A_FILE_OF_YOUR_OWN),
    asks(
        "scratches.make",
        "makes a scratch file of the person",
        A_FILE_OF_YOUR_OWN,
    ),
    asks(
        "scratches.show",
        CHOOSE,
        "editor.open-file opens a file by its path",
    ),
    asks("scratches.rename", TYPE, ASK),
    asks("scratches.move-to-project", TYPE, ASK),
    // The templates of files (docs/decisions/0193).
    asks("file-templates.new-file", CHOOSE, A_FILE_OF_YOUR_OWN),
    asks("file-templates.ask-name", TYPE, A_FILE_OF_YOUR_OWN),
    asks("file-templates.make", TYPE, A_FILE_OF_YOUR_OWN),
    asks(
        "file-templates.show",
        CHOOSE,
        "editor.open-file opens a file by its path",
    ),
    asks("file-templates.new-template", TYPE, ASK),
    asks("file-templates.save-file", TYPE, ASK),
    asks(
        "file-templates.save-as",
        "makes a template of the person",
        ASK,
    ),
    // The local history (docs/decisions/0193).
    asks(
        "local-history.put-label",
        TYPE,
        "local-history.put-label-as takes the name of the moment",
    ),
    // The notes of the project (docs/decisions/0185).
    asks(
        "todo.filter",
        CHOOSE,
        "look for the notes with a search in the files",
    ),
    asks(
        "todo.choose-scope",
        CHOOSE,
        "look for the notes with a search in the files",
    ),
    // The routes of the servers (R29, docs/decisions/0205).
    asks(
        "endpoints.filter",
        CHOOSE,
        "look for the routes with a search in the files",
    ),
    asks(
        "endpoints.new-request",
        "makes a file for the person to write requests in",
        "write a file `.http` in the project and open it with editor.open-file",
    ),
    asks(
        "endpoints.open-request",
        "makes a file for the person to write requests in",
        "write a file `.http` in the project and open it with editor.open-file",
    ),
    clipboard("endpoints.copy-path"),
    // Docker (R31, docs/decisions/0205).
    person(
        "docker.build-image",
        "runs the instructions of a file on this computer",
        RUN_IT_YOURSELF,
    ),
    person(
        "docker.compose-up",
        "runs the services of a file on this computer",
        RUN_IT_YOURSELF,
    ),
    person("docker.start", "starts a container", RUN_IT_YOURSELF),
    person("docker.stop", "stops a container", RUN_IT_YOURSELF),
    person(
        "docker.restart",
        "starts a container again",
        RUN_IT_YOURSELF,
    ),
    person(
        "docker.open-terminal",
        "opens a terminal in a container",
        RUN_IT_YOURSELF,
    ),
    person("docker.delete", "deletes from Docker", RUN_IT_YOURSELF),
    person("docker.delete-now", "deletes from Docker", RUN_IT_YOURSELF),
    asks(
        "docker.show-log",
        "opens a tab of the terminal for the person",
        RUN_IT_YOURSELF,
    ),
    asks(
        "docker.inspect",
        "opens a tab of the terminal for the person",
        RUN_IT_YOURSELF,
    ),
    asks(
        "docker.open-in-browser",
        "opens the browser of the person",
        ASK,
    ),
    clipboard("docker.copy-name"),
    asks("shell.explain", "opens the browser of the person", ASK),
    asks(
        "app.open",
        "opens the window of the system where a person chooses a file or a directory",
        ASK,
    ),
    asks(
        "app.open-project",
        "opens the window of the system where a person chooses a directory",
        ASK,
    ),
    asks("app.recent-projects", CHOOSE, ASK),
    asks(
        "app.new-project",
        TYPE,
        "make the files yourself, then ask the person to open the directory",
    ),
    asks("app.save-as-template", TYPE, ASK),
    asks(
        "app.save-as-template-called",
        "makes a template of the project in the settings of the person",
        ASK,
    ),
    asks("app.rename-project", TYPE, ASK),
    asks(
        "app.rename-project-to",
        "changes what the person calls the project",
        ASK,
    ),
    asks(
        "app.clone-repository",
        TYPE,
        "run `git clone` yourself, then ask the person to open the directory",
    ),
    asks(
        "app.quit",
        "ends WebCyclone, asking the person about unsaved documents and work that is not finished",
        ASK,
    ),
    asks(
        "app.close-project",
        "closes the project, asking the person about unsaved documents and work that is not finished",
        ASK,
    ),
    asks(
        "app.close-all-projects",
        "closes every project, asking the person about unsaved documents and work that is not finished",
        ASK,
    ),
    asks(
        "app.close-other-projects",
        "closes the other projects, asking the person about unsaved documents and work that is not finished",
        ASK,
    ),
    asks(
        "ui.status-bar-widgets",
        CHOOSE,
        "settings.set of `ui.hidden-status-widgets`",
    ),
    asks(
        "ui.set-background-picture",
        CHOOSE,
        "settings.set of `ui.background-picture`",
    ),
    asks("own-menus.new-list", TYPE, THE_QUICK_LISTS),
    asks("own-menus.make-list", CHOOSE, THE_QUICK_LISTS),
    asks("own-menus.add-to-list", CHOOSE, THE_QUICK_LISTS),
    asks("own-menus.choose-action", CHOOSE, THE_QUICK_LISTS),
    asks("own-menus.put", CHOOSE, THE_QUICK_LISTS),
    asks("own-menus.add-to-toolbar", CHOOSE, THE_TOOLBAR),
    asks("own-menus.add-to-menu", CHOOSE, THE_MENUS),
    asks("own-menus.hide-item", CHOOSE, THE_HIDDEN_ITEMS),
    asks("own-menus.toggle-item", CHOOSE, THE_HIDDEN_ITEMS),
    asks(
        "ui.quick-switch-scheme",
        CHOOSE,
        "ui.select-theme for the theme, settings.set of `ui.zoom` for the size of the window",
    ),
    asks(
        "ui.open-settings",
        "opens the window Settings for a person",
        "settings.list and settings.set",
    ),
    asks(
        "ui.export-settings",
        "asks the person where the file with their settings goes",
        "settings.list",
    ),
    asks(
        "ui.import-settings",
        "asks the person for a file with settings, which take the place of theirs",
        "settings.set",
    ),
    asks(
        "ui.import-vscode-settings",
        "asks the person which settings of VS Code they want here",
        "settings.set",
    ),
    asks(
        "ui.restore-default-settings",
        "asks the person before their settings go back to the standard",
        "settings.reset",
    ),
    asks(
        "ui.open-settings-file",
        "opens the settings file of the user in the editor for a person, making it if there is none",
        "settings.set, or edit the file yourself and call changes.commit",
    ),
    asks(
        "ui.show-changed-settings",
        "opens the settings window for a person",
        "settings.list says which layer a value comes from",
    ),
    asks(
        "ui.keymap-sheet",
        "opens the browser of the person",
        "commands.list says the keys of every command",
    ),
    asks(
        "ui.open-keymap-file",
        "opens the keymap file of the user in the editor for a person, making it if there is none",
        "keymap.bind and keymap.unbind, or edit the file yourself and call changes.commit",
    ),
    asks(
        "editor.go-to-line",
        TYPE,
        "editor.open-file with `path` and `line`",
    ),
    asks("editor.find", TYPE, "read the file yourself"),
    asks("editor.replace", TYPE, "edit the file yourself"),
    person(
        "editor.open-in-finder",
        "starts another application on the computer of the person",
        ASK,
    ),
    person(
        "editor.open-in-associated-application",
        "starts another application on the computer of the person",
        ASK,
    ),
    person(
        "editor.open-in-browser",
        "starts another application on the computer of the person",
        ASK,
    ),
    person(
        "editor.open-on-hosting",
        "opens a page in the browser of the person",
        ASK,
    ),
    person(
        "packages.install",
        "runs the package manager of the project in a terminal of the person, and with it the scripts of the packages",
        "run the package manager yourself",
    ),
    person(
        "packages.install-types",
        "runs the package manager of the project in a terminal of the person, and with it the scripts of the packages",
        "run the package manager yourself",
    ),
    asks("editor.open-file-path", CHOOSE, ASK),
    asks("editor.new-in-project", CHOOSE, MAKE_IT_YOURSELF),
    asks("project-tree.new", TYPE, MAKE_IT_YOURSELF),
    asks("project-tree.new-directory", TYPE, MAKE_IT_YOURSELF),
    asks("project-tree.new-typescript", TYPE, MAKE_IT_YOURSELF),
    asks("project-tree.new-tsx", TYPE, MAKE_IT_YOURSELF),
    asks("project-tree.new-javascript", TYPE, MAKE_IT_YOURSELF),
    asks("project-tree.new-html", TYPE, MAKE_IT_YOURSELF),
    asks("project-tree.new-stylesheet", TYPE, MAKE_IT_YOURSELF),
    asks("project-tree.new-json", TYPE, MAKE_IT_YOURSELF),
    asks(
        "editor.file-nesting",
        "opens the window Settings for a person",
        "settings.set of `project-tree.file-nesting` and `project-tree.nesting-rules`",
    ),
    asks(
        "editor.speed-search",
        TYPE,
        "tool-windows.content reads the rows of a tool window",
    ),
    asks(
        "editor.rename",
        "opens a field where a person types the new name",
        "edit the files yourself",
    ),
    asks(
        "editor.refactor-this",
        "opens the list of the refactorings, in which a person chooses one",
        "edit the files yourself",
    ),
    asks(
        "editor.introduce-variable",
        "asks which expression gets a name, which a person types",
        "edit the file yourself",
    ),
    asks(
        "editor.introduce-constant",
        "asks which expression becomes a constant, whose name a person types",
        "edit the file yourself",
    ),
    asks(
        "editor.introduce-field",
        "asks which expression becomes a field, whose name a person types",
        "edit the file yourself",
    ),
    asks(
        "editor.introduce-parameter",
        "asks which expression becomes a parameter, whose name a person types",
        "edit the file yourself",
    ),
    asks(
        "editor.extract-method",
        "asks where the selected code goes, and a person types the name of the function",
        "edit the file yourself",
    ),
    asks(
        "editor.extract-type-alias",
        "asks which type gets a name, which a person types",
        "edit the file yourself",
    ),
    asks(
        "editor.extract-interface",
        "asks which members an interface has, and a person types its name",
        "edit the file yourself",
    ),
    asks(
        "editor.copy-to",
        "asks the person for the name and the directory of a copy",
        COPY_IT_YOURSELF,
    ),
    asks(
        "project-tree.copy-to",
        "asks the person for the name and the directory of a copy",
        COPY_IT_YOURSELF,
    ),
    asks(
        "editor.inline",
        "asks which of the usages get the value of the name at the caret",
        "edit the file yourself",
    ),
    asks(
        "editor.change-signature",
        "asks for the name, the type and the parameters of the function at the caret",
        "edit the files yourself",
    ),
    asks(
        "editor.update-usages",
        "asks what the calls give for the parameters that were written into a function",
        "edit the files yourself",
    ),
    asks(
        "editor.move-symbol",
        "asks where what the file declares at the caret goes, or the file itself",
        "edit the files yourself",
    ),
    asks(
        "editor.show-intentions",
        CHOOSE,
        "edit the file yourself; diagnostics.list says what is wrong",
    ),
    asks("editor.complete", CHOOSE, "edit the file yourself"),
    asks(
        "editor.show-usages",
        CHOOSE,
        "read the files of the project yourself",
    ),
    asks("git.branches", CHOOSE, ANY_DIRECTORY),
    asks("git.branch-actions", CHOOSE, ANY_DIRECTORY),
    asks("git.new-branch", TYPE, ANY_DIRECTORY),
    asks("git.checkout-revision", TYPE, ANY_DIRECTORY),
    asks(
        "git.force-checkout",
        "asks the person to confirm that the changes of files are thrown away",
        ANY_DIRECTORY,
    ),
    asks(
        "git.show-files-in-the-way",
        CHOOSE,
        "`git status` in the directory of the repository names the files",
    ),
    clipboard("git.branch-copy-name"),
    asks(
        "git.compare-with-revision",
        CHOOSE,
        "git.compare-file-against with `path` and `revision`, any name git knows",
    ),
    asks(
        "git.compare-with-branch",
        CHOOSE,
        "git.compare-file-against with `path` and `revision`, any name git knows",
    ),
    asks("git.get-from-branch", CHOOSE, ANY_DIRECTORY),
    asks(
        "git.branch-files-diff",
        CHOOSE,
        "git.versions-diff with `old`, `new` and `path`",
    ),
    asks("git.merge-with-options", CHOOSE, ANY_DIRECTORY),
    asks("git.rebase-with-options", CHOOSE, ANY_DIRECTORY),
    asks("git.pull-with-options", CHOOSE, ANY_DIRECTORY),
    asks(
        "git.reset-to-remote-branch",
        "asks the person to confirm that local commits are dropped",
        ASK,
    ),
    asks(
        "git.branch-reset-to-tracked",
        "asks the person to confirm that local commits are dropped",
        ASK,
    ),
    asks("git.new-branch-only", TYPE, ANY_DIRECTORY),
    asks("git.clean-up-branches", CHOOSE, NAME_THE_MERGED),
    asks(
        "git.delete-merged-branches",
        "asks the person to confirm that the merged branches are deleted",
        NAME_THE_MERGED,
    ),
    asks(
        "git.branch-tracked",
        CHOOSE,
        "git.set-tracked-branch with `branch` and `upstream`, such as origin/main, or without it to track none",
    ),
    asks(
        "git.delete-tracked-branch",
        "asks the person to confirm that a branch goes on the server",
        ASK,
    ),
    asks("git.restore-branch-on-server", SENDS, SHOW_THE_PUSH),
    // The working trees (G26, docs/decisions/0195).
    asks("app.open-directory", ANOTHER_PROJECT, ASK),
    asks("git.open-worktree", ANOTHER_PROJECT, ASK),
    asks("git.open-worktree-of-branch", ANOTHER_PROJECT, ASK),
    asks("git.make-worktree", ANOTHER_PROJECT, MAKE_A_TREE),
    asks("git.worktrees", CHOOSE, MAKE_A_TREE),
    asks("git.worktree-actions", CHOOSE, MAKE_A_TREE),
    asks("git.new-worktree", TYPE, MAKE_A_TREE),
    asks("git.new-worktree-named", TYPE, MAKE_A_TREE),
    asks("git.branch-new-worktree", TYPE, MAKE_A_TREE),
    asks(
        "git.delete-worktree",
        "asks the person to confirm that a directory goes with its files",
        ASK,
    ),
    // Tags (G46, docs/decisions/0195).
    asks("git.new-tag", TYPE, MAKE_A_TAG),
    asks("git.new-tag-named", TYPE, MAKE_A_TAG),
    asks("git.new-tag-at", TYPE, MAKE_A_TAG),
    asks("git.push-tag", SENDS_A_TAG, TAGS_OF_THE_SERVER),
    asks("git.branch-push-tag", SENDS_A_TAG, TAGS_OF_THE_SERVER),
    asks("git.delete-tag-on-server", GOES_ON_THE_SERVER, ASK),
    asks("git.delete-last-tag-on-server", GOES_ON_THE_SERVER, ASK),
    asks("git.branch-delete-tag-on-server", GOES_ON_THE_SERVER, ASK),
    asks("git.restore-tag-on-server", SENDS_A_TAG, TAGS_OF_THE_SERVER),
    // The tree of the branches of the window Git (UI-24, docs/decisions/0149): the actions that ask a person.
    asks("git.branch-new", TYPE, ANY_DIRECTORY),
    asks(
        "git.branch-rename",
        TYPE,
        "git.rename-branch with `branch`, the branch, and `text`, the new name",
    ),
    asks(
        "git.branch-diff",
        CHOOSE,
        "git.branch-file-diff with `branch` and `path`",
    ),
    // A commit of the log (G8, docs/decisions/0197): the actions that ask a person.
    asks("git.log-new-branch", TYPE, ANY_DIRECTORY),
    asks(
        "git.log-new-tag",
        TYPE,
        "git.create-tag with `text`, the name, and `commit`",
    ),
    asks(
        "git.log-push-up-to-here",
        "shows the person the window where a part of the branch is pushed",
        ASK,
    ),
    asks(
        "git.log-rebase-onto",
        "asks the person to confirm that the commits of the branch are made anew",
        ASK,
    ),
    asks("git.log-reset-to-here", CHOOSE, ANY_DIRECTORY),
    asks("git.reset-head", TYPE, ANY_DIRECTORY),
    asks("git.choose-reset", CHOOSE, ANY_DIRECTORY),
    asks(
        "git.reset-hard",
        "asks the person to confirm that the changes of files are thrown away",
        ASK,
    ),
    // The lists of the files that differ (G10, docs/decisions/0197).
    asks(
        "git.log-compare-versions",
        CHOOSE,
        "git.versions-diff with `old`, `new` and `path`",
    ),
    asks(
        "git.log-compare-local",
        CHOOSE,
        "git.branch-file-diff with `branch`, the commit, and `path`",
    ),
    // A file of a commit goes back into the working tree (G14).
    asks(
        "git.log-file-get",
        "asks the person to confirm that the changes of the file are thrown away",
        "git restore --source=<commit> --worktree -- <path> in your own terminal",
    ),
    // Commits made anew (G11, G12, docs/decisions/0197).
    asks(
        "git.log-edit-message",
        TYPE,
        "git commit --amend or git rebase --interactive in your own terminal",
    ),
    asks(
        "git.log-squash",
        TYPE,
        "git rebase --interactive in your own terminal",
    ),
    asks(
        "git.log-drop",
        "asks the person to confirm that commits leave the branch",
        ASK,
    ),
    asks(
        "git.log-rebase-interactively",
        CHOOSE,
        "git rebase --interactive in your own terminal",
    ),
    // What the log looks like (G45, docs/decisions/0197).
    asks(
        "git.log-view-options",
        CHOOSE,
        "git log in your own terminal: the look of the window is the person's",
    ),
    // The fields of the filters of the log and Go to Hash/Branch/Tag (G44, docs/decisions/0197).
    asks(
        "git.log-select-branches",
        TYPE,
        "git.log-branches-typed with `text`, such as main, -topic, a..b",
    ),
    asks(
        "git.log-select-users",
        TYPE,
        "git.log-authors-typed with `text`, the names with commas between them",
    ),
    asks(
        "git.log-select-paths",
        TYPE,
        "git.log-paths-typed with `text`, the paths with commas between them",
    ),
    asks(
        "git.log-go-to",
        TYPE,
        "git.log-go-to-revision with `text`: a hash, a branch, a tag",
    ),
    // One file of the window Project is compared with another one (U19, docs/decisions/0193).
    asks(
        "git.compare-selected",
        CHOOSE,
        "git.compare-files with `old` and `new`",
    ),
    asks(
        "git.compare-with",
        TYPE,
        "git.compare-files with `old` and `new`",
    ),
    // The lists of the filters of the log of the window Git (UI-26, docs/decisions/0151).
    asks(
        "git.log-choose-branch",
        CHOOSE,
        "git.log-branch with `branch`, a full name such as refs/heads/main, or empty for all",
    ),
    asks(
        "git.log-choose-root",
        CHOOSE,
        "git.log-root with `root`: / and the directory of the repository in the project, or empty for all",
    ),
    asks(
        "git.log-choose-user",
        CHOOSE,
        "git.log-author with `author`, the name the log shows, or empty for all",
    ),
    asks(
        "git.log-choose-date",
        CHOOSE,
        "git.log-date with `date`: 24h, 7d, 30d or empty; git.log-date-range with `text`, such as 2026-12-01..2026-12-15",
    ),
    asks(
        "git.log-choose-paths",
        CHOOSE,
        "git.log-path with `path`, from the root of the repository, or empty for all",
    ),
    asks("git.stash", TYPE, ANY_DIRECTORY),
    asks("git.unstash", CHOOSE, ANY_DIRECTORY),
    asks("git.stash-actions", CHOOSE, ANY_DIRECTORY),
    asks(
        "git.stash-drop",
        "asks the person to confirm that a stash is dropped",
        ASK,
    ),
    // The window Commit and its shelf (UI-27, docs/decisions/0153): what rewrites the files or drops an entry is asked;
    // Shelve shelves what the person checked in the window, or opens the field of its message.
    asks(
        "git.rollback",
        "asks the person to confirm that the changes of files go back to the last commit",
        ASK,
    ),
    // The same for the files of a menu (G4, docs/decisions/0196).
    asks(
        "git.rollback-file",
        "asks the person to confirm that the changes of files go back to the last commit",
        ASK,
    ),
    asks(
        "git.rollback-chosen",
        "rolls back the files a person checked in the window Commit",
        ASK,
    ),
    asks(
        "git.delete-selected",
        "asks the person to confirm that files go to the Trash",
        ASK,
    ),
    // Add of what the repository ignores is a question (G6).
    asks(
        "git.add-file",
        "adds new files to git, and asks the person about the ones the repository ignores",
        "run git add in a terminal",
    ),
    asks(
        "git.add-selected",
        "adds the files a person selected in the window Commit, and asks about the ones the repository ignores",
        "run git add in a terminal",
    ),
    // The message of a commit and its hooks (G7).
    asks(
        "git.message-history",
        CHOOSE,
        "git.use-message with `text`, the message",
    ),
    asks(
        "git.amend-earlier",
        CHOOSE,
        "git.amend-this with `commit`, its id",
    ),
    asks(
        "git.toggle-hooks",
        "turns off the hooks that check the commits of a person",
        ASK,
    ),
    // The checks before a commit (G40).
    asks("git.check-imports", CHECKS, ASK),
    asks("git.check-format", CHECKS, ASK),
    asks("git.check-errors", CHECKS, ASK),
    asks("git.check-notes", CHECKS, ASK),
    asks("git.check-tests", CHECKS, ASK),
    asks(
        "git.commit-anyway",
        "commits what the checks of a person held back",
        "put right what the window Commit says, and tell the person that the commit is ready",
    ),
    asks(
        "git.commit-prepared",
        "is the answer of WebCyclone to its own question about the files of a commit",
        ASK,
    ),
    asks(
        "git.drop-shelved",
        "asks the person to confirm that shelved changes are dropped",
        ASK,
    ),
    asks(
        "git.shelve",
        "shelves the files a person checked in the window Commit, or opens a field where a person types the message",
        ANY_DIRECTORY,
    ),
    // The shelf and the options of the stash (G41).
    asks(
        "git.save-to-shelf",
        "copies the files a person checked in the window Commit, or opens a field where a person types the name",
        "git.save-to-shelf-as with `text`, the name, and `tracked` and `untracked`, the paths of the repository one a line",
    ),
    asks(
        "git.rename-shelved",
        TYPE,
        "git.rename-shelved-to with `text`, the name, and `stash`, its id",
    ),
    asks("git.branch-from-shelved", TYPE, ANY_DIRECTORY),
    asks(
        "git.drop-unshelved",
        "asks the person to confirm that stashes are dropped",
        ASK,
    ),
    asks(
        "git.clear-stashes",
        "asks the person to confirm that stashes are dropped",
        ASK,
    ),
    asks("git.stash-with-untracked", TYPE, ANY_DIRECTORY),
    asks("git.stash-keep-index", TYPE, ANY_DIRECTORY),
    // The changelists (G37).
    asks(
        "git.new-changelist",
        TYPE,
        "git.create-changelist with `text`, the name, and `paths`, one a line",
    ),
    asks(
        "git.edit-changelist",
        TYPE,
        "git.rename-changelist with `text`, the name, and `list`, its number",
    ),
    asks(
        "git.move-to-changelist",
        CHOOSE,
        "git.move-files-to-changelist with `list`, its number, and `paths`, one a line",
    ),
    // The patches (G42).
    asks("git.create-patch", TYPE, "run git diff in a terminal"),
    asks(
        "git.create-patch-of-file",
        TYPE,
        "run git diff in a terminal",
    ),
    asks(
        "git.create-patch-of-commit",
        TYPE,
        "run git format-patch in a terminal",
    ),
    asks(
        "git.create-patch-as",
        "writes a file where a person said",
        "run git diff in a terminal",
    ),
    asks("git.apply-patch", TYPE, "run git apply in a terminal"),
    asks(
        "git.apply-patch-from",
        CHOOSE,
        "run git apply in a terminal",
    ),
    asks(
        "git.apply-chosen-patch",
        "applies the files of a patch that a person checked",
        "run git apply in a terminal",
    ),
    asks(
        "git.cancel",
        "asks the person to confirm that an operation of git is stopped",
        ASK,
    ),
    asks(
        "git.abort",
        "asks the person to confirm that a merge or a rebase is aborted",
        ASK,
    ),
    // The conflicts and the lists of a difference (docs/decisions/0198).
    asks(
        "git.skip-commit",
        "asks the person to confirm that a commit is left out of a rebase",
        ASK,
    ),
    asks(
        "git.resolve-conflicts",
        "opens a tab where a person resolves the conflicts",
        "resolve the conflicts in the files yourself",
    ),
    asks(
        "git.conflicts-merge",
        "opens a tab where a person merges a file",
        "resolve the conflicts in the file yourself",
    ),
    asks(
        "git.merge-of-path",
        "opens a tab where a person merges a file",
        "resolve the conflicts in the file yourself",
    ),
    asks("git.merge-compare", CHOOSE, "compare the files yourself"),
    asks(
        "git.merge-edit",
        TYPE,
        "resolve the conflicts in the file yourself",
    ),
    asks(
        "git.diff-ignore-differences",
        CHOOSE,
        "set the setting git.diff-ignore",
    ),
    asks(
        "git.diff-options",
        CHOOSE,
        "set the settings git.diff-highlighting, git.diff-context-lines and the others of git.diff-*",
    ),
    // What is pushed other people see (G24, docs/decisions/0199): the person looks at the commits in the window Push Commits
    // and sends them; an agent shows it with git.push.
    asks("git.push-now", SENDS, SHOW_THE_PUSH),
    asks("git.push-commits", SENDS, SHOW_THE_PUSH),
    asks("git.commit-and-push", SENDS, SHOW_THE_PUSH),
    asks("git.push-force", SENDS, SHOW_THE_PUSH),
    asks("git.push-rejected-rebase", SENDS, SHOW_THE_PUSH),
    asks("git.push-rejected-merge", SENDS, SHOW_THE_PUSH),
    asks("git.push-rejected-force", SENDS, SHOW_THE_PUSH),
    asks("git.push-choose-target", CHOOSE, SHOW_THE_PUSH),
    // Where the commits of the person go is theirs to say (G50).
    asks("git.manage-remotes", CHOOSE, LOOK_AT_THE_REMOTES),
    asks("git.remote-actions", CHOOSE, LOOK_AT_THE_REMOTES),
    asks("git.remote-add", TYPE, ASK),
    asks("git.remote-add-name", TYPE, ASK),
    asks("git.remote-add-address", REMOTE_ADDRESS, ASK),
    asks("git.remote-edit", TYPE, ASK),
    asks("git.remote-set-address", REMOTE_ADDRESS, ASK),
    asks("git.remote-rename", TYPE, ASK),
    asks(
        "git.remote-remove",
        "asks the person to confirm that a remote is removed",
        ASK,
    ),
    // The signatures of the commits, new files and the way of an update are the person's to say (G56).
    asks("git.configure-gpg-key", CHOOSE, ASK),
    asks(
        "git.gpg-key-chosen",
        "changes who the commits of the person are signed by",
        ASK,
    ),
    asks("git.files-made", OF_THE_WINDOW, ADD_IT_YOURSELF),
    asks("git.files-deleted", OF_THE_WINDOW, ADD_IT_YOURSELF),
    asks("git.add-new-files", ANSWERS_FOR, ADD_IT_YOURSELF),
    asks("git.remove-deleted-files", ANSWERS_FOR, ADD_IT_YOURSELF),
    asks("git.update-by", ANSWERS_FOR, ANY_DIRECTORY),
    // The person sees one repository of several: the branch, the log, the changes (G51).
    asks("git.choose-repository", CHOOSE, ASK),
    asks("git.work-with-repository", OTHER_REPOSITORY, ANY_DIRECTORY),
    // The window Merge Requests (G27, docs/decisions/0200): who the person is on a server is theirs to say.
    asks("git.reviews-choose-state", CHOOSE, FILTER_THE_REVIEWS),
    asks("git.reviews-choose-author", CHOOSE, FILTER_THE_REVIEWS),
    asks("git.reviews-choose-assignee", CHOOSE, FILTER_THE_REVIEWS),
    asks("git.reviews-choose-reviewer", CHOOSE, FILTER_THE_REVIEWS),
    asks("git.reviews-choose-label", CHOOSE, FILTER_THE_REVIEWS),
    asks("git.review-browse", BROWSER, GIVE_THE_ADDRESS),
    clipboard("git.review-copy-url"),
    // The page of a merge request (G28): what other people see is done by the person only.
    asks("git.review-approve", OTHERS_SEE, ASK),
    asks("git.review-take-approval-back", OTHERS_SEE, ASK),
    asks("git.review-merge", OTHERS_SEE, ASK),
    asks("git.review-rebase", OTHERS_SEE, ASK),
    asks("git.review-close", OTHERS_SEE, ASK),
    asks("git.review-reopen", OTHERS_SEE, ASK),
    asks("git.review-post", OTHERS_SEE, ASK),
    asks("git.review-toggle-reviewer", OTHERS_SEE, ASK),
    asks("git.review-myself", OTHERS_SEE, ASK),
    asks("git.review-ask-again", OTHERS_SEE, ASK),
    asks("git.review-request", CHOOSE, ASK),
    asks(
        "git.review-choose-commit",
        CHOOSE,
        "git.review-show-commit with `commit`, the id of the commit",
    ),
    asks("git.review-open-pipeline", BROWSER, ASK),
    asks("git.review-open-issue", BROWSER, ASK),
    // The issues of Jira (G55): who the person is there is theirs to say.
    asks("git.jira-log-in", TYPE, ASK),
    asks("git.jira-log-out", ACCOUNTS, ASK),
    // SonarQube (L30, docs/decisions/0209): the issues of the server are read by their window and by the diagnostics.
    asks("git.sonar-log-in", TYPE, ASK),
    asks("git.sonar-log-out", ACCOUNTS, ASK),
    asks("git.sonar-choose-project", CHOOSE, ASK),
    asks("git.sonar-search-projects", TYPE, ASK),
    asks("git.sonar-search-projects-by", CHOOSE, ASK),
    asks("git.sonar-take-project", CHOOSE, ASK),
    asks("git.sonar-browse", BROWSER, GIVE_THE_ADDRESS),
    asks("git.sonar-rule", BROWSER, GIVE_THE_ADDRESS),
    // The tasks (R33): the state of an issue is changed for everybody.
    asks(
        "git.open-task",
        CHOOSE,
        "git.task-prepare with `issue`, the number of the issue",
    ),
    asks("git.search-tasks", TYPE, ASK),
    asks("git.search-tasks-by", CHOOSE, ASK),
    asks("git.open-task-now", CHANGES_AN_ISSUE, ASK),
    asks("git.task-choose-from", CHOOSE, SET_A_TASK),
    asks("git.task-choose-step", CHOOSE, SET_A_TASK),
    asks("git.switch-task", CHOOSE, ANY_DIRECTORY),
    asks("git.change-task-state", CHOOSE, ASK),
    asks("git.task-take-step", CHANGES_AN_ISSUE, ASK),
    asks("git.browse-task", BROWSER, ASK),
    asks(
        "git.review-toggle-viewed",
        "says what the person has read",
        ASK,
    ),
    // A new one (G30).
    asks("git.review-create-now", OTHERS_SEE, ASK),
    asks("git.review-new-source", CHOOSE, NEW_SET),
    asks("git.review-new-target", CHOOSE, NEW_SET),
    asks("git.review-new-assignees", CHOOSE, NEW_SET),
    asks("git.review-new-reviewers", CHOOSE, NEW_SET),
    asks("git.review-new-labels", CHOOSE, NEW_SET),
    asks("git.review-new-template", CHOOSE, NEW_SET),
    // What the person says there (G29).
    asks("git.review-comment", TYPE, ASK),
    asks("git.review-comment-line", TYPE, ASK),
    asks("git.review-comment-here", TYPE, ASK),
    asks("git.review-send-drafts", OTHERS_SEE, ASK),
    asks("git.review-ask-for-changes", TYPE, ASK),
    asks("git.review-attach", TYPE, ASK),
    asks("git.review-attach-file", OTHERS_SEE, ASK),
    asks("git.review-accounts", CHOOSE, ASK),
    asks("git.review-use-account", ACCOUNTS, ASK),
    asks("git.review-log-in", TYPE, ASK),
    asks("git.review-log-out", ACCOUNTS, ASK),
    asks("git.review-make-token", BROWSER, ASK),
    // The parts of the editors (docs/decisions/0175): a row goes below the name of its part.
    // --- The part `completion`.
    asks(
        "editor.type-matching-completion",
        CHOOSE,
        "edit the file yourself",
    ),
    asks(
        "editor.insert-live-template",
        CHOOSE,
        "edit the file yourself",
    ),
    asks(
        "editor.surround-with-live-template",
        CHOOSE,
        "edit the file yourself",
    ),
    asks(
        "editor.save-as-live-template",
        "opens a field where a person types the abbreviation, and writes into the templates of the user",
        ASK,
    ),
    asks(
        "editor.edit-live-templates",
        "opens the file of the templates of the user in the editor for a person, making it if there is none",
        ASK,
    ),
    asks(
        "editor.edit-external-tools",
        "opens the file of the external tools of the user in the editor for a person, making it if there is none",
        ASK,
    ),
    asks(
        "editor.edit-file-types",
        "opens the file of the types of files of the user in the editor for a person, making it if there is none",
        ASK,
    ),
    // --- The part `scopes`.
    asks(
        "editor.edit-scopes",
        "opens the file of the scopes of the user in the editor for a person, making it if there is none",
        ASK,
    ),
    asks(
        "editor.edit-scopes-of-the-project",
        "opens the file of the scopes of the project in the editor for a person, making it if there is none",
        "write the file `.webcyclone/scopes.toml` of the project yourself",
    ),
    // --- The part `find`.
    asks("editor.find-history", CHOOSE, "read the file yourself"),
    asks(
        "editor.replace-match",
        BY_THE_PANEL,
        "edit the file yourself",
    ),
    asks("editor.replace-all", BY_THE_PANEL, "edit the file yourself"),
    asks("editor.replace-in-files", TYPE, "edit the files yourself"),
    asks(
        "editor.find-replace-all",
        BY_THE_PANEL,
        "edit the files yourself",
    ),
    asks(
        "editor.find-replace-selected",
        BY_THE_PANEL,
        "edit the files yourself",
    ),
    asks("editor.find-show-tabs", CHOOSE, "search yourself"),
    asks("editor.recent-find-usages", CHOOSE, "search yourself"),
    asks("editor.find-usages-settings", CHOOSE, "search yourself"),
    // --- The part `carets`.
    // --- The part `typing`.
    clipboard("editor.paste-from-history"),
    asks(
        "editor.surround-with",
        CHOOSE,
        "write the code around it into the file",
    ),
    asks(
        "editor.unwrap",
        CHOOSE,
        "take the code around it away in the file",
    ),
    // --- The part `code_view`.
    asks(
        "editor.configure-gutter-icons",
        "opens the window Settings for a person",
        "settings.list and settings.set",
    ),
    asks(
        "editor.configure-sticky-lines",
        "opens the window Settings for a person",
        "settings.list and settings.set",
    ),
    asks(
        "editor.configure-breadcrumbs",
        "opens the window Settings for a person",
        "settings.list and settings.set",
    ),
    asks(
        "editor.configure-soft-wrap",
        "opens the window Settings for a person",
        "settings.list and settings.set",
    ),
    asks(
        "editor.hierarchy-view-options",
        CHOOSE,
        "settings.set for the order and the scope of the window Hierarchy",
    ),
    asks(
        "editor.configure-inlay-hints",
        "opens the window Settings for a person",
        "settings.list and settings.set",
    ),
    asks("editor.choose-encoding", CHOOSE, EDIT_THE_FILE),
    // --- The part `regexp`.
    asks("editor.check-regexp", TYPE, TRY_IT_YOURSELF),
    asks("editor.explain-regexp", TYPE, TRY_IT_YOURSELF),
    // --- The part `injected`.
    asks(
        "editor.inject-language",
        CHOOSE,
        "write the comment `/* language=SQL */` before the string yourself",
    ),
    asks("editor.edit-fragment", TYPE, "edit the file yourself"),
    // --- The part `kinds`.
    person(
        "editor.open-in-external-editor",
        "starts another application on the computer of the person",
        ASK,
    ),
    asks("editor.choose-indentation", CHOOSE, EDIT_THE_FILE),
    asks("editor.override-file-type", CHOOSE, ASK),
    asks(
        "editor.choose-json-schema",
        CHOOSE,
        "settings.set with `data-files.schemas`",
    ),
    asks("editor.highlighting-level", CHOOSE, ASK),
    asks("editor.choose-typescript-server", CHOOSE, ASK),
    person(
        "editor.toggle-read-only",
        "changes whether a file may be written",
        ASK,
    ),
    asks(
        "editor.associate-with-file-type",
        CHOOSE,
        "settings.set with `editor.file-types`",
    ),
    // --- The part `http` (R27).
    person("editor.http-send", SENDS_A_REQUEST, SEND_IT_YOURSELF),
    person("editor.http-send-all", SENDS_A_REQUEST, SEND_IT_YOURSELF),
    asks("editor.http-cancel", "ends the requests of the person", ASK),
    asks("editor.http-environment", CHOOSE, ASK),
    asks(
        "editor.http-open-body",
        "opens what a server answered the person",
        ASK,
    ),
    clipboard("editor.http-copy-as-curl"),
    asks(
        "editor.http-import-postman",
        "makes files for the person out of the ones of Postman",
        ASK,
    ),
    asks(
        "editor.http-new-file",
        "makes a file for the person to write requests in",
        "write a file `.http` in the project and open it with editor.open-file",
    ),
    // --- The part `menu`.
    clipboard("editor.copy-files"),
    clipboard("editor.copy-path"),
    clipboard("editor.copy-file-name"),
    clipboard("editor.copy-path-from-content-root"),
    clipboard("editor.copy-path-from-repository-root"),
    clipboard("editor.copy-reference"),
    clipboard("editor.copy-hosting-link"),
    clipboard("editor.copy-path-or-reference"),
    // --- The part `splits`.
    // --- The part `tabs`.
    asks(
        "editor.show-hidden-tabs",
        "opens a list where a person chooses a tab",
        "editor.open-file with the `path` of the file",
    ),
    // --- The part `problems`.
    asks(
        "editor.show-problem-fixes",
        "opens a list where a person chooses a fix",
        "edit the file yourself",
    ),
    clipboard("editor.copy-problems"),
    asks(
        "editor.inspect-code",
        "opens a menu where a person chooses what is inspected",
        CHECK_THE_FILES,
    ),
    // The linters are programs of the project: the person is asked about each run (L13, docs/decisions/0212).
    asks("editor.inspect-project", RUNS_A_LINTER, CHECK_THE_FILES),
    asks("editor.inspect-uncommitted", RUNS_A_LINTER, CHECK_THE_FILES),
    asks("editor.inspect-directory", RUNS_A_LINTER, CHECK_THE_FILES),
    asks("editor.inspect-file", RUNS_A_LINTER, CHECK_THE_FILES),
    asks("editor.inspect-scope", RUNS_A_LINTER, CHECK_THE_FILES),
    asks("editor.inspect-again", RUNS_A_LINTER, CHECK_THE_FILES),
    asks("lsp.inspect-code", RUNS_A_LINTER, CHECK_THE_FILES),
    asks(
        "editor.problems-view-options",
        "opens a menu where a person chooses what the window Problems shows",
        "settings.set changes the settings editor.problems-errors, editor.problems-warnings, editor.problems-notes, \
         editor.problems-by-severity, editor.problems-order and editor.problems-autoscroll",
    ),
    // --- The part `source`.
    asks(
        "lsp.services",
        "opens a list where a person chooses what to do with the language services",
        "lsp.restart and lsp.restart-checks; code.check looks at the files after the person agrees",
    ),
    asks(
        "lsp.answering",
        "says who answers about TypeScript, which a person chooses",
        ASK,
    ),
    asks("editor.generate", CHOOSE, "edit the file yourself"),
    asks("project-tree.reformat-code", CHOOSE, FORMAT_THE_FILES),
    asks(
        "project-tree.optimize-imports",
        CHOOSE,
        "edit the files yourself",
    ),
    asks(
        "project-tree.reformat-with-prettier",
        CHOOSE,
        FORMAT_THE_FILES,
    ),
    asks(
        "editor.reformat-files-with-prettier",
        CHOOSE,
        FORMAT_THE_FILES,
    ),
    asks("editor.reformat-files", CHOOSE, FORMAT_THE_FILES),
    asks(
        "editor.code-cleanup",
        "opens a window where a person chooses which files are cleaned up",
        FORMAT_THE_FILES,
    ),
    asks(
        "editor.silent-code-cleanup",
        "changes many files as the person chose the last time",
        FORMAT_THE_FILES,
    ),
    asks(
        "editor.prepare-files",
        "puts the files of a commit in order when the window Commit asks for it",
        FORMAT_THE_FILES,
    ),
    asks(
        "editor.optimize-imports-in-files",
        CHOOSE,
        "edit the files yourself",
    ),
    asks("editor.implement-members", CHOOSE, "edit the file yourself"),
    asks("editor.override-methods", CHOOSE, "edit the file yourself"),
    asks(
        "editor.reformat-file",
        "opens a window where a person chooses what is formatted",
        FORMAT_THE_FILES,
    ),
    // --- The tool windows and the notifications (docs/decisions/0188).
    asks(
        "ui.go-to-agent-question",
        "takes the keyboard from what the person types",
        ASK,
    ),
    asks(
        "ui.close-first-notification",
        "closes a card a person may not have read",
        ASK,
    ),
    asks(
        "ui.close-all-notifications",
        "closes the cards a person may not have read",
        ASK,
    ),
    asks("ui.layouts", CHOOSE, ASK),
    asks("ui.save-layout", LAYOUTS, ASK),
    asks("ui.save-layout-as", LAYOUTS, ASK),
    asks("ui.rename-layout", LAYOUTS, ASK),
    asks("ui.delete-layout", LAYOUTS, ASK),
    // --- What changes the project or starts a program of it without a question (docs/decisions/0212, section 11).
    // Text of a file that is open.
    asks("editor.undo", CHANGES_THE_TEXT, EDIT_THE_FILE),
    asks("editor.redo", CHANGES_THE_TEXT, EDIT_THE_FILE),
    asks("editor.revert-change", CHANGES_THE_TEXT, EDIT_THE_FILE),
    asks(
        "editor.undo-replace-in-files",
        CHANGES_THE_TEXT,
        EDIT_THE_FILE,
    ),
    asks("editor.convert-export", CHANGES_THE_TEXT, EDIT_THE_FILE),
    asks("editor.convert-import", CHANGES_THE_TEXT, EDIT_THE_FILE),
    asks(
        "editor.introduce-destructuring",
        CHANGES_THE_TEXT,
        EDIT_THE_FILE,
    ),
    asks("editor.convert-parameters", CHANGES_THE_TEXT, EDIT_THE_FILE),
    asks("editor.expand-word", CHANGES_THE_TEXT, EDIT_THE_FILE),
    asks("editor.expand-word-back", CHANGES_THE_TEXT, EDIT_THE_FILE),
    asks("editor.comment-line", CHANGES_THE_TEXT, EDIT_THE_FILE),
    asks("editor.comment-block", CHANGES_THE_TEXT, EDIT_THE_FILE),
    asks("editor.duplicate-line", CHANGES_THE_TEXT, EDIT_THE_FILE),
    asks("editor.delete-line", CHANGES_THE_TEXT, EDIT_THE_FILE),
    asks("editor.move-line-up", CHANGES_THE_TEXT, EDIT_THE_FILE),
    asks("editor.move-line-down", CHANGES_THE_TEXT, EDIT_THE_FILE),
    asks("editor.join-lines", CHANGES_THE_TEXT, EDIT_THE_FILE),
    asks("editor.start-new-line", CHANGES_THE_TEXT, EDIT_THE_FILE),
    asks(
        "editor.start-new-line-before",
        CHANGES_THE_TEXT,
        EDIT_THE_FILE,
    ),
    asks("editor.split-line", CHANGES_THE_TEXT, EDIT_THE_FILE),
    asks("editor.toggle-case", CHANGES_THE_TEXT, EDIT_THE_FILE),
    asks("editor.sort-lines", CHANGES_THE_TEXT, EDIT_THE_FILE),
    asks("editor.reverse-lines", CHANGES_THE_TEXT, EDIT_THE_FILE),
    asks("editor.fix-doc-comment", CHANGES_THE_TEXT, EDIT_THE_FILE),
    asks("editor.complete-statement", CHANGES_THE_TEXT, EDIT_THE_FILE),
    asks("editor.move-statement-up", CHANGES_THE_TEXT, EDIT_THE_FILE),
    asks(
        "editor.move-statement-down",
        CHANGES_THE_TEXT,
        EDIT_THE_FILE,
    ),
    asks("editor.move-element-left", CHANGES_THE_TEXT, EDIT_THE_FILE),
    asks("editor.move-element-right", CHANGES_THE_TEXT, EDIT_THE_FILE),
    asks(
        "editor.add-byte-order-mark",
        CHANGES_THE_TEXT,
        EDIT_THE_FILE,
    ),
    asks(
        "editor.remove-byte-order-mark",
        CHANGES_THE_TEXT,
        EDIT_THE_FILE,
    ),
    asks(
        "editor.convert-indents-to-spaces",
        CHANGES_THE_TEXT,
        EDIT_THE_FILE,
    ),
    asks(
        "editor.convert-indents-to-tabs",
        CHANGES_THE_TEXT,
        EDIT_THE_FILE,
    ),
    asks("editor.auto-indent-lines", CHANGES_THE_TEXT, EDIT_THE_FILE),
    asks("editor.apply-first-fix", CHANGES_THE_TEXT, EDIT_THE_FILE),
    asks(
        "editor.remove-unused-imports",
        CHANGES_THE_TEXT,
        EDIT_THE_FILE,
    ),
    asks("editor.sort-imports", CHANGES_THE_TEXT, EDIT_THE_FILE),
    asks("editor.undo-code-cleanup", CHANGES_THE_TEXT, EDIT_THE_FILE),
    asks(
        "editor.line-separator-crlf",
        CHANGES_THE_TEXT,
        EDIT_THE_FILE,
    ),
    asks("editor.line-separator-lf", CHANGES_THE_TEXT, EDIT_THE_FILE),
    asks("editor.line-separator-cr", CHANGES_THE_TEXT, EDIT_THE_FILE),
    asks("editor.uninject-language", CHANGES_THE_TEXT, EDIT_THE_FILE),
    asks("editor.markdown-bold", CHANGES_THE_TEXT, EDIT_THE_FILE),
    asks("editor.markdown-italic", CHANGES_THE_TEXT, EDIT_THE_FILE),
    asks(
        "editor.markdown-strikethrough",
        CHANGES_THE_TEXT,
        EDIT_THE_FILE,
    ),
    asks("editor.markdown-code", CHANGES_THE_TEXT, EDIT_THE_FILE),
    asks("editor.markdown-link", CHANGES_THE_TEXT, EDIT_THE_FILE),
    asks("editor.markdown-image", CHANGES_THE_TEXT, EDIT_THE_FILE),
    asks("editor.markdown-bullets", CHANGES_THE_TEXT, EDIT_THE_FILE),
    asks("editor.markdown-numbers", CHANGES_THE_TEXT, EDIT_THE_FILE),
    asks("editor.markdown-tasks", CHANGES_THE_TEXT, EDIT_THE_FILE),
    asks("editor.markdown-table", CHANGES_THE_TEXT, EDIT_THE_FILE),
    asks("editor.markdown-contents", CHANGES_THE_TEXT, EDIT_THE_FILE),
    asks("editor.markdown-paragraph", CHANGES_THE_TEXT, EDIT_THE_FILE),
    asks("editor.markdown-heading-1", CHANGES_THE_TEXT, EDIT_THE_FILE),
    asks("editor.markdown-heading-2", CHANGES_THE_TEXT, EDIT_THE_FILE),
    asks("editor.markdown-heading-3", CHANGES_THE_TEXT, EDIT_THE_FILE),
    asks("editor.markdown-heading-4", CHANGES_THE_TEXT, EDIT_THE_FILE),
    asks("editor.markdown-heading-5", CHANGES_THE_TEXT, EDIT_THE_FILE),
    asks("editor.markdown-heading-6", CHANGES_THE_TEXT, EDIT_THE_FILE),
    asks("editor.markdown-row-above", CHANGES_THE_TEXT, EDIT_THE_FILE),
    asks("editor.markdown-row-below", CHANGES_THE_TEXT, EDIT_THE_FILE),
    asks("editor.markdown-row-up", CHANGES_THE_TEXT, EDIT_THE_FILE),
    asks("editor.markdown-row-down", CHANGES_THE_TEXT, EDIT_THE_FILE),
    asks(
        "editor.markdown-row-delete",
        CHANGES_THE_TEXT,
        EDIT_THE_FILE,
    ),
    asks(
        "editor.markdown-column-before",
        CHANGES_THE_TEXT,
        EDIT_THE_FILE,
    ),
    asks(
        "editor.markdown-column-after",
        CHANGES_THE_TEXT,
        EDIT_THE_FILE,
    ),
    asks(
        "editor.markdown-column-left",
        CHANGES_THE_TEXT,
        EDIT_THE_FILE,
    ),
    asks(
        "editor.markdown-column-right",
        CHANGES_THE_TEXT,
        EDIT_THE_FILE,
    ),
    asks(
        "editor.markdown-column-delete",
        CHANGES_THE_TEXT,
        EDIT_THE_FILE,
    ),
    asks(
        "editor.markdown-align-none",
        CHANGES_THE_TEXT,
        EDIT_THE_FILE,
    ),
    asks(
        "editor.markdown-align-left",
        CHANGES_THE_TEXT,
        EDIT_THE_FILE,
    ),
    asks(
        "editor.markdown-align-center",
        CHANGES_THE_TEXT,
        EDIT_THE_FILE,
    ),
    asks(
        "editor.markdown-align-right",
        CHANGES_THE_TEXT,
        EDIT_THE_FILE,
    ),
    asks("editor.reformat", CHANGES_THE_TEXT, FORMAT_THE_FILES),
    asks("editor.optimize-imports", CHANGES_THE_TEXT, EDIT_THE_FILE),
    asks(
        "editor.reformat-with-prettier",
        CHANGES_THE_TEXT,
        FORMAT_THE_FILES,
    ),
    // The question of a file that changed on the disk too.
    asks("editor.keep-changes", ANSWERS_FOR, ASK),
    asks("editor.reload-from-disk", ANSWERS_FOR, ASK),
    // Files and directories of the project.
    asks("editor.create-file", MAKES_FILES, MAKE_IT_YOURSELF),
    asks("editor.create-directory", MAKES_FILES, MAKE_IT_YOURSELF),
    asks("editor.copy-file", MAKES_FILES, MAKE_IT_YOURSELF),
    asks("project-tree.create", MAKES_FILES, MAKE_IT_YOURSELF),
    asks(
        "project-tree.new-package-json",
        MAKES_FILES,
        MAKE_IT_YOURSELF,
    ),
    asks(
        "project-tree.new-editorconfig",
        MAKES_FILES,
        MAKE_IT_YOURSELF,
    ),
    // Settings that everybody who works on the project has.
    asks("editor.take-code-style", OF_THE_PROJECT, ASK),
    asks("editor.mark-directory-as-excluded", OF_THE_PROJECT, ASK),
    asks("editor.mark-directory-as-tests", OF_THE_PROJECT, ASK),
    asks("editor.mark-directory-as-resources", OF_THE_PROJECT, ASK),
    asks("editor.spelling-save-to-project", OF_THE_PROJECT, ASK),
    asks("lsp.eslint-code-style", OF_THE_PROJECT, ASK),
    // Programs.
    asks("terminal.rerun", RUNS_A_PROGRAM, ASK_TO_START_IT),
    asks(
        "terminal.stop-program",
        "ends a program that the person runs",
        ASK,
    ),
    asks("lsp.check-project", RUNS_THE_COMPILER, CHECK_THE_FILES),
    asks("lsp.download", "downloads a program from the network", ASK),
    // Git: the files of the working tree.
    asks("git.pull", CHANGES_THE_TREE, ANY_DIRECTORY),
    asks("git.create-branch", CHANGES_THE_TREE, ANY_DIRECTORY),
    asks("git.checkout", CHANGES_THE_TREE, ANY_DIRECTORY),
    asks("git.merge", CHANGES_THE_TREE, ANY_DIRECTORY),
    asks("git.rebase", CHANGES_THE_TREE, ANY_DIRECTORY),
    asks(
        "git.checkout-revision-named",
        CHANGES_THE_TREE,
        ANY_DIRECTORY,
    ),
    asks("git.smart-checkout", CHANGES_THE_TREE, ANY_DIRECTORY),
    asks("git.join-branch", CHANGES_THE_TREE, ANY_DIRECTORY),
    asks("git.checkout-rebased", CHANGES_THE_TREE, ANY_DIRECTORY),
    asks("git.take-file-from", CHANGES_THE_TREE, ANY_DIRECTORY),
    asks("git.checkout-anyway", CHANGES_THE_TREE, ANY_DIRECTORY),
    asks("git.revert-difference", CHANGES_THE_TREE, ANY_DIRECTORY),
    asks("git.unshelve", CHANGES_THE_TREE, ANY_DIRECTORY),
    asks("git.unshelve-and-drop", CHANGES_THE_TREE, ANY_DIRECTORY),
    asks("git.unshelve-with-index", CHANGES_THE_TREE, ANY_DIRECTORY),
    asks("git.shelve-with-message", CHANGES_THE_TREE, ANY_DIRECTORY),
    asks("git.stash-create", CHANGES_THE_TREE, ANY_DIRECTORY),
    asks("git.stash-apply", CHANGES_THE_TREE, ANY_DIRECTORY),
    asks("git.stash-pop", CHANGES_THE_TREE, ANY_DIRECTORY),
    asks("git.stash-silently", CHANGES_THE_TREE, ANY_DIRECTORY),
    asks("git.branch-from-stash", CHANGES_THE_TREE, ANY_DIRECTORY),
    asks("git.continue", CHANGES_THE_TREE, ANY_DIRECTORY),
    asks(
        "git.conflicts-accept-yours",
        CHANGES_THE_TREE,
        ANY_DIRECTORY,
    ),
    asks(
        "git.conflicts-accept-theirs",
        CHANGES_THE_TREE,
        ANY_DIRECTORY,
    ),
    asks("git.branch-checkout", CHANGES_THE_TREE, ANY_DIRECTORY),
    asks(
        "git.branch-checkout-rebase",
        CHANGES_THE_TREE,
        ANY_DIRECTORY,
    ),
    asks(
        "git.branch-checkout-update",
        CHANGES_THE_TREE,
        ANY_DIRECTORY,
    ),
    asks("git.branch-rebase", CHANGES_THE_TREE, ANY_DIRECTORY),
    asks("git.branch-merge", CHANGES_THE_TREE, ANY_DIRECTORY),
    asks("git.branch-update", CHANGES_THE_TREE, ANY_DIRECTORY),
    asks("git.branch-pull-rebase", CHANGES_THE_TREE, ANY_DIRECTORY),
    asks("git.branch-pull-merge", CHANGES_THE_TREE, ANY_DIRECTORY),
    asks("git.log-checkout-revision", CHANGES_THE_TREE, ANY_DIRECTORY),
    asks("git.log-files-cherry-pick", CHANGES_THE_TREE, ANY_DIRECTORY),
    asks("git.log-files-revert", CHANGES_THE_TREE, ANY_DIRECTORY),
    asks("git.log-cherry-pick", CHANGES_THE_TREE, ANY_DIRECTORY),
    asks("git.log-revert", CHANGES_THE_TREE, ANY_DIRECTORY),
    asks("git.history-undo", CHANGES_THE_TREE, ANY_DIRECTORY),
    asks("git.reset-to", CHANGES_THE_TREE, ANY_DIRECTORY),
    asks("git.rewrite-start", CHANGES_THE_TREE, ANY_DIRECTORY),
    asks("git.review-checkout", CHANGES_THE_TREE, ANY_DIRECTORY),
    asks(
        "git.review-resolve-conflicts",
        CHANGES_THE_TREE,
        ANY_DIRECTORY,
    ),
    asks("git.create-repository", CHANGES_THE_TREE, ANY_DIRECTORY),
    asks("git.ignore-file", CHANGES_THE_TREE, EDIT_THE_FILE),
    asks("git.ignore-selected", CHANGES_THE_TREE, EDIT_THE_FILE),
    asks("git.exclude-file", CHANGES_THE_TREE, EDIT_THE_FILE),
    asks("git.exclude-selected", CHANGES_THE_TREE, EDIT_THE_FILE),
    // The window of the merge of a file.
    asks(
        "git.merge-take-changes",
        MERGES,
        "resolve the conflict in the file yourself",
    ),
    asks(
        "git.merge-take-changes-of-yours",
        MERGES,
        "resolve the conflict in the file yourself",
    ),
    asks(
        "git.merge-take-changes-of-theirs",
        MERGES,
        "resolve the conflict in the file yourself",
    ),
    asks(
        "git.merge-resolve-simple",
        MERGES,
        "resolve the conflict in the file yourself",
    ),
    asks(
        "git.merge-use-yours",
        MERGES,
        "resolve the conflict in the file yourself",
    ),
    asks(
        "git.merge-use-theirs",
        MERGES,
        "resolve the conflict in the file yourself",
    ),
    asks(
        "git.merge-undo",
        MERGES,
        "resolve the conflict in the file yourself",
    ),
    asks(
        "git.merge-redo",
        MERGES,
        "resolve the conflict in the file yourself",
    ),
    asks(
        "git.merge-apply",
        MERGES,
        "resolve the conflict in the file yourself",
    ),
    asks(
        "git.merge-cancel",
        MERGES,
        "resolve the conflict in the file yourself",
    ),
    asks(
        "git.merge-accept-yours",
        MERGES,
        "resolve the conflict in the file yourself",
    ),
    asks(
        "git.merge-accept-theirs",
        MERGES,
        "resolve the conflict in the file yourself",
    ),
    // Commits and branches.
    asks("git.commit", COMMITS, ANY_DIRECTORY),
    asks(
        "git.log-undo-commit",
        "takes back the last commit of the person",
        ASK,
    ),
    asks("git.delete-branch", DELETES_A_BRANCH, ASK),
    asks("git.delete-branch-of-worktree", DELETES_A_BRANCH, ASK),
    asks("git.delete-following-branches", DELETES_A_BRANCH, ASK),
    asks("git.branch-delete", DELETES_A_BRANCH, ASK),
];

/// The commands that ask the person what to do with a document that is not saved: closed while one is open, run
/// without a window otherwise (docs/decisions/0097).
pub const WHEN_UNSAVED: [&str; 8] = [
    "editor.close-tab",
    "editor.close-other-tabs",
    // --- The part `tabs`.
    "editor.close-all-tabs",
    "editor.close-all-but-pinned-tabs",
    "editor.close-tabs-to-the-left",
    "editor.close-tabs-to-the-right",
    "editor.close-read-only-tabs",
    "editor.close-unmodified-tabs",
];

/// What [`closed`] needs to know about the project of the call.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Facts {
    /// The command is the answer of a confirmation (`Registry::is_confirmation_answer`).
    pub confirmation_answer: bool,
    /// A document of the project has changes that are not on the disk.
    pub unsaved: bool,
}

/// What a command of External Tools does (R32, docs/decisions/0202): they have no rows, a person names them.
const TOOL: &str = "starts a program that the person wrote into the file of their external tools";
/// The words `closed.md` says of the commands of the quick lists (U57): they have no rows either.
pub const RUN_ONE_OF_THEM: &str =
    "run the command itself: the setting `ui.quick-lists` has the lists";

/// The code `commands.execute` refuses `command` with, and why; `None`: an agent may run it.
pub fn closed(command: &str, facts: Facts) -> Option<(ErrorCode, &'static str, &'static str)> {
    if let Some(row) = CLOSED.iter().find(|row| row.command == command) {
        return Some((row.code, row.why, row.instead));
    }
    if command.starts_with(EXTERNAL_TOOL) {
        return Some((
            ErrorCode::ControlPersonOnly,
            TOOL,
            "run the program yourself",
        ));
    }
    if command.starts_with(QUICK_LIST) {
        return Some((ErrorCode::DialogsNotAsked, CHOOSE, RUN_ONE_OF_THEM));
    }
    if facts.confirmation_answer {
        return Some((
            ErrorCode::CommandsConfirmationOnly,
            "is the answer of a question, which only the button a person presses runs",
            "ask the person to run the command that asks the question and to answer it: in a call of an agent the \
             question is not asked",
        ));
    }
    if facts.unsaved && WHEN_UNSAVED.contains(&command) {
        return Some((
            ErrorCode::DialogsNotAsked,
            "asks the person what to do with a document that is not saved",
            "save the documents first with editor.save-all, then close",
        ));
    }
    None
}

/// Whether an agent may run `command` (AG-5): the refusal says why and what to do instead. `commands.execute` asks it
/// before the command runs; so does the core for a command a plugin starts in a call an agent started.
pub fn may_execute(command: &str, facts: Facts) -> Result<(), ApiError> {
    match closed(command, facts) {
        None => Ok(()),
        Some((code, why, instead)) => Err(code.error(
            format!("commands.execute: command {command}"),
            format!("the command {command} {why}: an agent of the control API does not run it"),
            "a command without `closed` in commands.list",
            instead,
        )),
    }
}

/// A setting only a person changes (AG-5, docs/decisions/0097, section 4): its value gives, turns on or lets what is
/// closed to an agent. So is every setting whose description says it names a program — its path, its arguments, its
/// environment (`program` of `settings.wit`, [`may_change_described`], docs/decisions/0102): WebCyclone would start
/// what an agent that reaches only the socket names, and the Undo of the person would run it. The rest of the
/// described settings of the core and of the plugins an agent changes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ClosedSetting {
    pub key: &'static str,
    /// What the setting does, after "the setting".
    pub why: &'static str,
}

pub const CLOSED_SETTINGS: [ClosedSetting; 6] = [
    ClosedSetting {
        key: "app.control-api",
        why: "turns the control API on and off: what agents may do at all is the person's to say",
    },
    ClosedSetting {
        key: "data-files.schemas-from-the-network",
        why: "lets the schemas that a file names come from the network",
    },
    ClosedSetting {
        key: "editor.files-of-plugins",
        why: "gives a plugin the files that the program has a language for",
    },
    ClosedSetting {
        key: "editor.typescript-answers",
        why: "says whose language server answers for TypeScript: the one of the project or the one of a plugin",
    },
    ClosedSetting {
        key: "terminal.programs-write-the-clipboard",
        why: "lets the programs in the terminal write the clipboard of the system",
    },
    ClosedSetting {
        key: "ui.quiet-notifications",
        why: "says which notifications are not shown: an agent must not silence what a person is told",
    },
];

/// Whether an agent may set or reset the setting `key` (AG-5).
pub fn may_change_setting(key: &str) -> Result<(), ApiError> {
    match CLOSED_SETTINGS.iter().find(|closed| closed.key == key) {
        None => Ok(()),
        Some(closed) => Err(ErrorCode::ControlPersonOnly.error(
            format!("setting {key}"),
            format!("the setting {key} {}: only a person changes it", closed.why),
            "a setting of settings.list that is not closed to an agent",
            "ask the person to change it in the window Settings",
        )),
    }
}

/// Whether an agent may set or reset the described setting `key` (AG-5): [`may_change_setting`], and never one whose
/// description says it names a program (`program`, docs/decisions/0102). The handler asks it with the registry of the
/// project; the server, which has none, asks [`may_change_setting`].
pub fn may_change_described(key: &str, program: bool) -> Result<(), ApiError> {
    may_change_setting(key)?;
    match program {
        false => Ok(()),
        true => Err(ErrorCode::ControlPersonOnly.error(
            format!("setting {key}"),
            format!(
                "the setting {key} names a program that WebCyclone or a plugin starts — its path, its arguments or its \
                 environment: only a person changes it, so that nothing starts what an agent named"
            ),
            "a setting of settings.list without `closed`",
            "ask the person to change it in the window Settings",
        )),
    }
}

/// The words `closed.md` says of the settings that name programs (`program`).
pub const PROGRAM_SETTINGS: &str = "every setting whose description says it names a program that WebCyclone or a \
                                    plugin starts — its path, its arguments or its environment —, such as `git.path`, \
                                    `terminal.shell-path`, `terminal.shell-arguments` and `lsp.node`: WebCyclone would \
                                    start what an agent named, and the Undo of the person would run it";

/// What the server refuses from the input of a method before its handler runs, for every face: a command of
/// [`CLOSED`] for `commands.execute`, a setting of [`CLOSED_SETTINGS`] for `settings.set` and `settings.reset`. What
/// needs the project — the answers of confirmations, unsaved documents — the handler asks.
pub fn check_input(input: &Input) -> Result<(), ApiError> {
    if let Some(execute) = input.downcast_ref::<CommandsExecuteInput>() {
        return may_execute(&execute.command, Facts::default());
    }
    if let Some(set) = input.downcast_ref::<SettingsSetInput>() {
        return may_change_setting(&set.key);
    }
    if let Some(reset) = input.downcast_ref::<SettingsResetInput>() {
        return may_change_setting(&reset.key);
    }
    Ok(())
}
