//! `plugins.port-check` (step 4 of stage 6, AG-13, AG-6; docs/decisions/0125, 0127, 0129): compiles `rust/src/` of a
//! plugin in the sandbox of the system and answers the messages of the compiler.
//!
//! The work goes off the main thread (AR-4): the toolchain and the closed set are looked at and laid out in a
//! background task — the set into `<data>/rust-sets`, a refused write of it tried again (docs/decisions/0114) —, and
//! `cargo check` runs on a thread of its own under the watchdog, shown as an operation of the project with a button
//! that stops it. An agent that goes away, or the limit of the method, stops it the same way: the future of the build
//! is dropped. Nothing of the folder of the plugin is written, and the plugin runs on as it did.

use std::path::Path;

use webcyclone_control_api::{
    Call, Handlers, Pending,
    methods::plugins::{
        Build, CompilerHint, CompilerLevel, CompilerMessage, CompilerPlace, PluginInput,
        PluginsPortCheck, PluginsPortCheckAnswer,
    },
};
use webcyclone_core::{
    TrustLevel,
    api::{errors::ApiError, plugins::PortState},
    rust_build::{self, BUILDS, BuildRequest, BuildSet, Built, Hint, Level, Message, Mode, Place},
    writes::{self, Kind, Patience},
};
use webcyclone_plugin_host::set;
use webcyclone_ui::State;

use super::super::acting::project_of;
use crate::program;

/// The messages an answer shows, the errors first; the rest are counted in `not_shown`.
pub const SHOWN_MESSAGES: usize = 50;

/// A text of a message longer than this is cut: a note of the linker names every file it was given.
const LONGEST_TEXT: usize = 2000;

pub(super) fn register(handlers: &mut Handlers<State>) {
    handlers.long::<PluginsPortCheck>(check);
}

fn check(cx: &mut State, call: Call, input: PluginInput) -> Pending<PluginsPortCheckAnswer> {
    let PluginInput { plugin: id } = input;
    let found = (|| -> Result<_, ApiError> {
        let app = project_of(cx, &call)?;
        if app
            .registry
            .plugin(&id)
            .is_some_and(|info| info.trust == TrustLevel::BuiltIn)
        {
            return Err(webcyclone_control_api::plugins::acting::built_in(&id));
        }
        let mut statuses: Vec<_> = app
            .plugins
            .statuses()
            .into_iter()
            .filter(|status| status.id == id)
            .collect();
        statuses.sort_by_key(|status| status.origin);
        let status = statuses.into_iter().next().ok_or_else(|| {
            let statuses = app.plugins.statuses();
            webcyclone_control_api::plugins::acting::not_found(
                &id,
                statuses.iter().map(|status| status.id.as_str()),
            )
        })?;
        // The host reads `rust/` of the folder — a directory, not a link — where it reads `frozen/`.
        if status.port == PortState::None {
            return Err(rust_build::no_port(&id, &status.folder));
        }
        let data = program::of_window(cx)
            .user
            .as_ref()
            .map(|paths| paths.data_dir().to_owned())
            .ok_or_else(|| rust_build::no_data_directory(&id))?;
        let name = status.name.clone().unwrap_or_else(|| id.clone());
        Ok((app, status.folder, data, name))
    })();
    let (app, folder, data, name) = match found {
        Ok(found) => found,
        Err(error) => return Pending::ready(Err(error)),
    };
    let toolchain = app.rust_toolchain.clone();
    let operations = app.registry.operations();
    // What waits for the disk: the toolchain — the person is asked when it is missing —, the set laid out.
    let ready = program::off_main(cx, {
        let (id, data) = (id.clone(), data.clone());
        async move {
            let root = toolchain.require()?;
            let set = laid_out_set(&id, &data.join(set::SETS)).await?;
            Ok::<_, ApiError>((root, set))
        }
    });
    Pending::new(async move {
        let (root, set) = ready.await?;
        let sources = folder.join("rust").join("src");
        let request = BuildRequest::new(&id, &sources, set, &root, &data.join(BUILDS), Mode::Check);
        let built = rust_build::build_in_background(request, &name, operations.as_ref()).await?;
        Ok(PluginsPortCheckAnswer {
            plugin: id,
            build: build(built),
        })
    })
}

/// The closed set of the host laid out in `<data>/rust-sets`, as the builder takes it. A write the system refused is
/// tried again (docs/decisions/0114): the set is laid out whole or not at all.
pub(super) async fn laid_out_set(id: &str, parent: &Path) -> Result<BuildSet, ApiError> {
    let into = parent.to_owned();
    let written = writes::write(
        parent,
        writes::Place::Data,
        Kind::Whole,
        Patience::Again,
        None,
        move || {
            let set = set::lay_out(&into).map_err(|error| refused(&into, error))?;
            set.build_set().map_err(|error| refused(&into, error))
        },
    );
    written
        .await
        .map_err(|error| rust_build::set_not_laid_out(id, parent, &error))
}

/// An error of the layout with why the system refused it, so that a refusal of the process is tried again.
fn refused(dir: &Path, error: std::io::Error) -> std::io::Error {
    writes::failed_to_write(writes::Place::Data, dir, error)
}

/// The answer of the build: the errors first, each level in the order the compiler said them; at most
/// [`SHOWN_MESSAGES`].
pub fn build(built: Built) -> Build {
    let mut messages = built.messages;
    // A stable sort: the order of the compiler within a level.
    messages.sort_by_key(|message| message.level != Level::Error);
    let not_shown = messages.len().saturating_sub(SHOWN_MESSAGES) as u32;
    messages.truncate(SHOWN_MESSAGES);
    Build {
        passed: built.passed,
        messages: messages.into_iter().map(message).collect(),
        not_shown,
    }
}

fn message(message: Message) -> CompilerMessage {
    CompilerMessage {
        level: level(message.level),
        code: message.code,
        message: cut(message.message),
        place: message.place.map(place),
        label: message.label.map(cut),
        hints: message.hints.into_iter().map(hint).collect(),
    }
}

fn hint(hint: Hint) -> CompilerHint {
    CompilerHint {
        level: level(hint.level),
        message: cut(hint.message),
        place: hint.place.map(place),
        replacement: hint.replacement.map(cut),
    }
}

fn place(place: Place) -> CompilerPlace {
    CompilerPlace {
        path: place.path,
        line: place.line,
        column: place.column,
        end_line: place.end_line,
        end_column: place.end_column,
    }
}

fn level(level: Level) -> CompilerLevel {
    match level {
        Level::Error => CompilerLevel::Error,
        Level::Warning => CompilerLevel::Warning,
        Level::Note => CompilerLevel::Note,
        Level::Help => CompilerLevel::Help,
    }
}

fn cut(text: String) -> String {
    match text.char_indices().nth(LONGEST_TEXT) {
        Some((at, _)) => format!("{}…", &text[..at]),
        None => text,
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    fn said(level: Level, text: &str) -> Message {
        Message {
            level,
            code: None,
            message: text.to_owned(),
            place: None,
            label: None,
            hints: Vec::new(),
        }
    }

    /// AG-6 (docs/decisions/0125): the errors first, each level in the order of the compiler; at most fifty with the
    /// rest counted; a text past its limit cut.
    #[test]
    fn ag6_the_errors_come_first_and_an_answer_has_at_most_fifty() {
        let mut messages = vec![
            said(Level::Warning, "w1"),
            said(Level::Error, "e1"),
            said(Level::Note, "n1"),
            said(Level::Error, "e2"),
        ];
        messages.extend((2..62).map(|index| said(Level::Warning, &format!("w{index}"))));
        messages.push(said(Level::Error, &"x".repeat(5000)));
        let answer = build(Built {
            passed: false,
            messages,
            module: None,
            took: Duration::ZERO,
            processor: Duration::ZERO,
            peak_memory: 0,
            most_processes: 0,
            sources: String::new(),
        });
        assert!(!answer.passed);
        assert_eq!(answer.messages.len(), SHOWN_MESSAGES);
        assert_eq!(answer.not_shown, 15);
        let texts: Vec<&str> = answer
            .messages
            .iter()
            .map(|message| message.message.as_str())
            .collect();
        assert_eq!(texts[..2], ["e1", "e2"]);
        assert_eq!(texts[2].chars().count(), LONGEST_TEXT + 1, "cut");
        assert_eq!(texts[3..6], ["w1", "n1", "w2"]);
        assert!(
            answer.messages[..3]
                .iter()
                .all(|message| message.level == CompilerLevel::Error)
        );
    }
}
