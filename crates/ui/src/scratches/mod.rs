//! Scratch files (U47, docs/decisions/0193): a file in any language that belongs to no project. Every project shows the
//! same ones, and one lives until the person deletes it. The plugin `scratches` has the commands and the lists; the files
//! are of the program ([`files`]), so the plugins know them as every document and nobody asks before the first edit.
//!
//! New Scratch File is done by the window, which knows where the focus is: with a text selected in the editor the file
//! has that text and its language, as in WebStorm; else the person chooses a language.

pub mod files;

use std::{collections::BTreeSet, path::Path, sync::Arc};

use rune::Tx;
use webcyclone_core::{
    Calls, DocumentStore, LANGUAGES, Paths, ProjectPaths,
    api::{
        BoxFuture, Handlers, Host, Plugin, VERSION,
        command_handler::CommandHandler,
        commands::{Argument, Command, Parameter},
        dialogs::TextPrompt,
        errors::ApiError,
        icons::{ActionIcon, Icon},
        languages::Language,
        manifest::{Contribution, Manifest, StringResource},
        pick_list_handler::PickListHandler,
        pick_lists::{PickAnchor, PickItem, PickList},
        project::{ChangeKind, FileChange, ProjectEvent},
        search::CommandTarget,
        texts::{Label, Message},
        values::ValueKind,
    },
    error::ErrorCode,
};
use webcyclone_view_api::MainThreadCommands;

use crate::{
    editor::{
        Editor,
        bookmarks::plugin::text_of,
        files::{self as project_files, Found},
        kinds::{foreign::Allow, types},
        plugin::{OPEN_FILE, PATH},
        requests::{Asker, Request},
    },
    shell::places::Focus,
    window::{Done, State},
};
use files::Directory;

pub const PLUGIN: &str = "scratches";

/// Makes a scratch file: of the selected text, or in the language the person chooses.
pub const NEW: &str = "scratches.new";
/// The list of the scratch files.
pub const SHOW: &str = "scratches.show";
/// These are about the scratch file the person is in (`path`: another one); elsewhere they ask which one.
pub const RENAME: &str = "scratches.rename";
pub const MOVE_TO_PROJECT: &str = "scratches.move-to-project";
pub const DELETE: &str = "scratches.delete";

/// What the lists and the fields run: makes a file in a language (`language`) with a text (`text`)…
pub const MAKE: &str = "scratches.make";
/// …gives a file (`path`) the name that was typed (`text`)…
pub const RENAME_AS: &str = "scratches.rename-as";
/// …and takes it to a path of the project (`text`).
pub const MOVE_AS: &str = "scratches.move-as";

/// The lists: the languages, and the files for what the context says.
pub const WHICH_LANGUAGE: &str = "scratches.languages";
pub const WHICH_FILE: &str = "scratches.files";
/// The fields.
pub const NEW_NAME: &str = "scratches.new-name";
pub const PLACE: &str = "scratches.place";

pub const LANGUAGE: &str = "language";
pub const TEXT: &str = "text";

/// What the plugin works with in its project.
pub struct Parts {
    pub host: Host,
    pub calls: Calls,
    pub paths: Arc<ProjectPaths>,
    /// Where the person is.
    pub store: DocumentStore,
    /// Asks the editors of the window.
    pub asker: Asker,
    /// The files of the person; without them there is no place for a scratch file.
    pub user: Option<Paths>,
    /// Asks the window for what it does.
    pub window: MainThreadCommands,
}

pub fn plugin(parts: Parts) -> Plugin {
    let handler = Arc::new(Handler(parts));
    Plugin {
        manifest: Manifest {
            id: PLUGIN.into(),
            name_key: "scratches.title".into(),
            version: env!("CARGO_PKG_VERSION").into(),
            api_version: VERSION.into(),
            contributions: contributions(),
            strings: vec![StringResource {
                locale: "en".into(),
                toml: include_str!("../../locales/scratches.en.toml").into(),
            }],
            implementation: None,
            main: None,
            activation: Vec::new(),
            permissions: None,
        },
        handlers: Handlers {
            command_handler: Some(handler.clone()),
            pick_list_handler: Some(handler),
            ..Handlers::default()
        },
    }
}

fn contributions() -> Vec<Contribution> {
    let command = |id: &str, title_key: &str, parameters: &[(&str, bool)]| {
        let parameters = parameters.iter().map(|&(name, required)| Parameter {
            name: name.into(),
            kind: ValueKind::Text,
            required,
        });
        Contribution::from(Command {
            id: id.into(),
            title_key: title_key.into(),
            condition: None,
            parameters: parameters.collect(),
        })
    };
    let list = |id: &str, title_key: &str| {
        Contribution::from(PickList {
            id: id.into(),
            title_key: title_key.into(),
            placeholder_key: Some(title_key.into()),
        })
    };
    let prompt = |id: &str, title_key: &str, runs: &str| {
        Contribution::from(TextPrompt {
            id: id.into(),
            title_key: title_key.into(),
            placeholder_key: None,
            command: runs.into(),
        })
    };
    let of_a_file: &[(&str, bool)] = &[(PATH, false)];
    let typed: &[(&str, bool)] = &[(TEXT, true), (PATH, true)];
    vec![
        command(NEW, "scratches.commands.new", &[]),
        command(SHOW, "scratches.commands.show", &[]),
        command(RENAME, "scratches.commands.rename", of_a_file),
        command(MOVE_TO_PROJECT, "scratches.commands.move", of_a_file),
        command(DELETE, "scratches.commands.delete", of_a_file),
        // Required parameters keep them out of Find Action.
        command(
            MAKE,
            "scratches.commands.new",
            &[(LANGUAGE, true), (TEXT, false)],
        ),
        command(RENAME_AS, "scratches.commands.rename", typed),
        command(MOVE_AS, "scratches.commands.move", typed),
        list(WHICH_LANGUAGE, "scratches.which_language"),
        list(WHICH_FILE, "scratches.title"),
        prompt(NEW_NAME, "scratches.new_name", RENAME_AS),
        prompt(PLACE, "scratches.place", MOVE_AS),
    ]
}

/// The person may edit the scratch files without the question about files that are not of the project (E22).
pub(crate) fn are_own(editor: &mut Editor, user: Option<&Paths>) {
    if let Some(user) = user {
        let any = Directory::of(user).file("any");
        let allowed = &mut editor.parts.kinds.allowed;
        allowed.allow(&any.to_string_lossy(), Allow::Directory);
    }
}

/// What the person selected in the editor in front, with its language; `None`: nothing, or they are in a tool window.
fn selected(s: &State) -> Option<(String, String)> {
    if matches!(s.shell.places.focus(), Focus::ToolWindow(_)) {
        return None;
    }
    let tab = s.editor.front()?;
    let carets = tab.edit.carets();
    let mut selections: Vec<_> = carets
        .iter()
        .map(|caret| caret.anchor.min(caret.focus)..caret.anchor.max(caret.focus))
        .filter(|selection| !selection.is_empty())
        .collect();
    selections.sort_by_key(|selection| selection.start);
    let texts: Vec<&str> = selections
        .into_iter()
        .map(|selection| &tab.edit.text[selection])
        .collect();
    (!texts.is_empty()).then(|| (tab.language.clone(), texts.join("\n")))
}

/// The command that the window does.
pub fn run(s: &mut State, command: &str, args: Vec<Argument>, _tx: &mut Tx) -> Done {
    if command != NEW {
        return Done::NotMine(args);
    }
    let selected = selected(s);
    let Some(project) = &s.project else {
        return Done::Did(Ok(()));
    };
    let commands = &project.host.commands;
    Done::Did(match selected {
        Some((language, text)) => commands.execute(
            MAKE.into(),
            vec![Argument::new(LANGUAGE, language), Argument::new(TEXT, text)],
        ),
        None => commands.execute(SHOW.into(), vec![Argument::new(LANGUAGE, "")]),
    })
}
