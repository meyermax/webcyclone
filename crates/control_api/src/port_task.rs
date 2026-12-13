//! The task of the port of a plugin to Rust (AG-12, docs/decisions/0130): what `plugins.port` answers, what an agent
//! a person starts for the port gets as its first message, and `rust/TASK.md` — one function, [`task`], makes it of
//! what the host read ([`Facts`]), and [`task_file`] writes that task as the file.
//!
//! The methods that come after a port — compiling the sources, turning the version in Rust on — wait for the steps
//! that make their handlers (`crate::NOT_YET`). The task names a method only when it answers: each line of [`AFTER`]
//! has its method, and the line is in the task once the method is out of `NOT_YET` — the step that gives the handler
//! removes the entry, and its line is said from then on; no text an agent reads names a method that does not answer.

use std::path::{Path, PathBuf};

use webcyclone_core::ErrorCode;

use crate::{
    methods::{
        plugins::{PluginsPortActivate, PluginsPortCheck, PortTask},
        recording::{RecordingStart, RecordingStop},
    },
    not_yet::is_waiting,
    table::Spec,
};

/// A handler of the start of a port.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Handler {
    /// As the contract and the recordings name it: `command-handler.run`.
    pub name: String,
    /// The method of `export default` of the TypeScript: `commandHandler.run`.
    pub method: String,
    /// What of `plugin.toml` reaches it: `command acme.todo.refresh`.
    pub by: Vec<String>,
    /// A contribution needs it (`plugin.missing-handler` without it) — the run of a command, the event of a document
    /// listener —: a version in Rust is turned on only when a recording calls it. The event of a setting, and a handler
    /// a contribution can use and works without, is not needed.
    pub required: bool,
}

/// A recording of the plugin.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Recording {
    pub name: String,
    /// Absolute.
    pub file: PathBuf,
    /// The calls into the plugin it has.
    pub calls: usize,
    /// The handlers it calls, as the contract names them.
    pub handlers: Vec<String>,
    /// Why a replay cannot read it.
    pub unreadable: Option<String>,
}

/// What the host read of the plugin and its snapshot for the task.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Facts {
    pub id: String,
    /// In the language of the interface.
    pub name: String,
    /// The folder of the plugin, absolute.
    pub folder: PathBuf,
    /// The modules of the snapshot from the folder of the plugin, the entry last: `frozen/src/main.ts`.
    pub modules: Vec<String>,
    /// The handlers of the start, in the order of the SDK.
    pub handlers: Vec<Handler>,
    pub recordings: Vec<Recording>,
}

impl Facts {
    /// The handlers the contributions need and no recording calls: the rule of the gate of a port.
    pub fn uncovered(&self) -> Vec<String> {
        let called = |name: &str| {
            self.recordings
                .iter()
                .any(|recording| recording.handlers.iter().any(|handler| handler == name))
        };
        let handlers = self.handlers.iter().filter(|handler| handler.required);
        let handlers = handlers.map(|handler| handler.name.clone());
        handlers.filter(|name| !called(name)).collect()
    }
}

/// What comes after the sources are written, in order: a method, and the sentence of the task about it. A line is said
/// once its method answers.
pub const AFTER: [(&str, &str); 2] = [
    (
        PluginsPortCheck::METHOD.name,
        "Check the sources with `plugins.port-check`: it compiles them as the build of the version in Rust does and \
         answers each message of the compiler with its place in `rust/src/`; correct them until `passed` is true.",
    ),
    (
        PluginsPortActivate::METHOD.name,
        "Turn the version in Rust on with `plugins.port-activate`: it builds the module, replays every recording \
         against it in an instance of its own and turns it on, in place of the TypeScript and without a restart, only \
         when every handler of the start is called by a recording and none of them differs; otherwise `refused` says \
         why, with the messages of the compiler or each difference and its place in the recording, and the TypeScript \
         runs on.",
    ),
];

/// Whether a method answers: it is out of `NOT_YET`.
fn answers(method: &str) -> bool {
    !is_waiting(method)
}

/// What the task says while the method that turns a version in Rust on — the last of [`AFTER`] — waits, and the
/// ones before it answer: so that no text promises a step an agent cannot take.
pub const NOT_TURNED_ON: &str = "This WebCyclone does not turn a version in Rust on yet: a port ends at a passing \
                                 check, and a later version of WebCyclone replays the recordings against it and turns \
                                 it on.";

/// Whether the method that turns a version in Rust on answers, by `answers`.
pub fn turns_on(answers: &dyn Fn(&str) -> bool) -> bool {
    AFTER.last().is_some_and(|(method, _)| answers(method))
}

/// The lines of [`AFTER`] whose methods answer, in order.
fn after(answers: &dyn Fn(&str) -> bool) -> Vec<(&'static str, &'static str)> {
    AFTER
        .into_iter()
        .filter(|(method, _)| answers(method))
        .collect()
}

/// The rules of a port, the same for every plugin: what the build refuses and what the replay compares.
pub const RULES: [&str; 11] = [
    "write only files `.rs` into `rust/src/`, `lib.rs` the root, other files modules of it; WebCyclone writes \
     `Cargo.toml` and the rest of the build itself, in a copy of its own, and reads nothing else of `rust/`",
    "the crate has one dependency, `webcyclone_plugin_sdk`: no other crate, no build script, no procedural macro, no \
     `unsafe`",
    "the version in Rust is the same plugin: the manifest, the permissions, the contributions and the texts of the \
     snapshot are its own; it calls the same services, through `webcyclone_plugin_sdk::api`, and has no file, network, \
     environment, program or thread but the ones the services give",
    "a panic ends the instance and loses its memory: an exception of the TypeScript becomes an `Err`, never an `unwrap`, \
     an `expect` or an index that may be out of bounds",
    "the errors of the plugin itself — `throw new ApiError(…)` — are repeated with the same code, message, expected and \
     fix, word for word: `webcyclone_plugin_sdk::error(code, message, fix)`, or an `ApiError { … }` of its own when the \
     TypeScript gives `expected` too; the replay compares them",
    "the services are called in the order the TypeScript calls them, with the same arguments, and the arguments are \
     computed in the same order: the replay compares the calls of each handler in order",
    "the answers of the handlers are compared as values, an error by its code and its texts, an error of the host by \
     its code; places are not compared",
    "what the plugin reads of the clocks comes back from the recording: read the time where the TypeScript reads \
     `Date.now()`; what it makes of random numbers is not compared",
    "the strings and the positions of the services are in units of UTF-16, as in TypeScript: count and cut text where \
     the TypeScript does with `encode_utf16`; a `Map` and a `Set` keep the order things were put in; sorting strings in \
     TypeScript compares units of UTF-16",
    "the limit of a call is checked at every `.await`: long work without one is stopped by the host and ends the \
     instance; keep the state of the module in a `thread_local!` and hold no borrow of it across an `.await`",
    "a handler of the start answers `port.not-ported` until it is ported: replace each; an event whose method the \
     default export of the TypeScript does not have is removed, with its line in `activate`",
];

/// Where the folder of the plugin is said: in the answer and the first message of an agent, as it is; in
/// `rust/TASK.md`, which goes with the folder, as the folder above `rust/`.
#[derive(Clone, Copy)]
enum Folder<'a> {
    Absolute(&'a Path),
    OfTheFile,
}

/// The task of the port: what `plugins.port` answers and an agent a person starts gets first. `written` is empty: the
/// caller says what it wrote.
pub fn task(facts: &Facts) -> PortTask {
    task_with(facts, &answers)
}

/// [`task`] as if the methods `answers` says were the ones that answer: for the tests of the lines of the steps that
/// give their handlers later.
#[doc(hidden)]
pub fn task_with(facts: &Facts, answers: &dyn Fn(&str) -> bool) -> PortTask {
    let folder = &facts.folder;
    let absolute = |path: &str| folder.join(path).display().to_string();
    PortTask {
        text: text(facts, Folder::Absolute(folder), answers),
        snapshot: absolute("frozen"),
        modules: facts.modules.clone(),
        recordings: facts
            .recordings
            .iter()
            .map(|recording| recording.file.display().to_string())
            .collect(),
        handlers: facts
            .handlers
            .iter()
            .map(|handler| handler.name.clone())
            .collect(),
        uncovered: facts.uncovered(),
        sources: absolute("rust/src"),
        written: Vec::new(),
        rules: RULES.iter().map(|rule| (*rule).to_owned()).collect(),
        next: after(answers)
            .into_iter()
            .map(|(method, _)| method.to_owned())
            .collect(),
    }
}

/// The few sentences of the task.
fn text(facts: &Facts, folder: Folder, answers: &dyn Fn(&str) -> bool) -> String {
    let (of, task) = match folder {
        Folder::Absolute(path) => (
            format!("of its folder {}", path.display()),
            format!("{}", path.join("rust/TASK.md").display()),
        ),
        Folder::OfTheFile => ("of its folder".to_owned(), "this file".to_owned()),
    };
    let recordings = facts.recordings.len();
    let mut text = format!(
        "Port the plugin {} ({}) to Rust: write `rust/src/` {of} so that the version in Rust does what the TypeScript \
         of its snapshot `frozen/` does, ",
        facts.name, facts.id
    );
    text.push_str(&match recordings {
        0 => format!(
            "which no recording shows yet: record its scenarios first with `{}` and `{}`, since a version in Rust is \
             turned on only when it replays every recording of the plugin.",
            RecordingStart::METHOD.name,
            RecordingStop::METHOD.name
        ),
        1 => "as its recording shows.".to_owned(),
        count => format!("as its {count} recordings show."),
    });
    text.push_str(&format!(
        " The task in full — the modules, the handlers, the recordings, the rules — is {task}; `rust/src/lib.rs` has \
         a function for each handler, which answers `{}` until it is ported.",
        ErrorCode::PortNotPorted.as_str()
    ));
    let after = after(answers);
    match after.is_empty() {
        true => text.push_str(
            " This WebCyclone cannot compile a port or turn it on yet: write the sources, which a later version \
             checks.",
        ),
        false => {
            for (_, sentence) in after {
                text.push(' ');
                text.push_str(sentence);
            }
            if !turns_on(answers) {
                text.push(' ');
                text.push_str(NOT_TURNED_ON);
            }
        }
    }
    text
}

/// `rust/TASK.md`: the task with every path from the folder of the plugin, so that the file says the same wherever
/// the folder goes.
pub fn task_file(facts: &Facts) -> String {
    task_file_with(facts, &answers)
}

/// [`task_file`] as if the methods `answers` says were the ones that answer.
#[doc(hidden)]
pub fn task_file_with(facts: &Facts, answers: &dyn Fn(&str) -> bool) -> String {
    let mut file = format!("# The port of {} ({}) to Rust\n\n", facts.name, facts.id);
    file.push_str(&text(facts, Folder::OfTheFile, answers));
    file.push_str(
        "\n\nWebCyclone wrote this file when the port began and writes it anew at every port; the paths are relative to \
         the folder of the plugin, the folder above `rust/`.\n\n## What to port\n\n",
    );
    file.push_str(
        "The snapshot of the TypeScript in `frozen/` is the specification of the port and is not changed. Its \
         manifest, `frozen/plugin.toml`, is the one of the version in Rust too. Its modules, in the order they run, \
         the entry last:\n\n",
    );
    match facts.modules.is_empty() {
        true => file.push_str("- none: the plugin has no code\n"),
        false => {
            for module in &facts.modules {
                file.push_str(&format!("- `{module}`\n"));
            }
        }
    }
    file.push_str(
        "\n## The handlers\n\nEach is a function of `rust/src/lib.rs`, which its comment says where to port from; the \
         start answers `port.not-ported` until it is ported. A handler a contribution needs — the run of a command, \
         the event of a document listener — must be called by a recording before the version in Rust is turned on; \
         the others — the event of a setting, a handler a contribution can use and works without — need not be, and an \
         event the default export of the TypeScript does not have is removed.\n\n| Handler | In the TypeScript | Reached by | Needed | Called by the \
         recordings |\n| --- | --- | --- | --- | --- |\n",
    );
    for handler in &facts.handlers {
        let called: Vec<String> = facts
            .recordings
            .iter()
            .filter(|recording| recording.handlers.contains(&handler.name))
            .map(|recording| format!("`{}`", recording.name))
            .collect();
        let called = match called.is_empty() {
            true => "none".to_owned(),
            false => called.join(", "),
        };
        let needed = match handler.required {
            true => "yes",
            false => "no",
        };
        file.push_str(&format!(
            "| `{}` | `{}` | {} | {needed} | {called} |\n",
            handler.name,
            handler.method,
            handler.by.join(", ")
        ));
    }
    if facts.handlers.is_empty() {
        file.push_str("| none | | | | |\n");
    }
    let uncovered = facts.uncovered();
    if !uncovered.is_empty() {
        let names: Vec<String> = uncovered.iter().map(|name| format!("`{name}`")).collect();
        file.push_str(&format!(
            "\nNo recording calls {}: a version in Rust is turned on only when a recording reaches each handler its \
             contributions need. Record a scenario that reaches each with `{}` and `{}`, then port it again: the task \
             says the recordings anew.\n",
            names.join(", "),
            RecordingStart::METHOD.name,
            RecordingStop::METHOD.name
        ));
    }
    file.push_str("\n## The recordings\n\n");
    match facts.recordings.is_empty() {
        true => file.push_str(&format!(
            "None in `recordings/`. Record the scenarios of the plugin first with `{}` and `{}`: without them no \
             version in Rust is turned on.\n",
            RecordingStart::METHOD.name,
            RecordingStop::METHOD.name
        )),
        false => {
            file.push_str(
                "In `recordings/`; each is replayed against the version in Rust before it is turned on:\n\n",
            );
            for recording in &facts.recordings {
                let path = recording
                    .file
                    .strip_prefix(&facts.folder)
                    .unwrap_or(&recording.file)
                    .display()
                    .to_string();
                let state = match &recording.unreadable {
                    Some(why) => format!("cannot be replayed: {why}"),
                    None => format!("{} calls into the plugin", recording.calls),
                };
                file.push_str(&format!("- `{path}`: {state}\n"));
            }
        }
    }
    file.push_str("\n## The rules\n\n");
    for rule in RULES {
        file.push_str(&format!("- {rule}\n"));
    }
    file.push_str("\n## When the sources are written\n\n");
    let after = after(answers);
    match after.is_empty() {
        true => file.push_str(
            "This WebCyclone cannot compile a port or turn it on yet: a later version checks the sources.\n",
        ),
        false => {
            for (_, sentence) in after {
                file.push_str(&format!("- {sentence}\n"));
            }
            if !turns_on(answers) {
                file.push_str(&format!("\n{NOT_TURNED_ON}\n"));
            }
        }
    }
    file
}
