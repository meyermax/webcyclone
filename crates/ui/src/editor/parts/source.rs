//! The imports, the formatting, what a save does and the code the editor writes itself (N2, N15, N20–N25, N51–N53,
//! docs/decisions/0183).

use rune::Tx;
use rust_i18n::t;
use webcyclone_core::api::{
    commands::{Argument, Command},
    errors::ApiError,
    manifest::Contribution,
    settings::Setting,
    values::{Value, ValueKind},
};

use super::Part;
use crate::{
    editor::{
        code_view::settings,
        language::tools,
        source::{self, Background, imports},
    },
    key_contexts,
    window::State,
};

/// What the part keeps for the window.
#[derive(Default)]
pub struct InWindow {
    pub background: Background,
    /// The unknown names of the text in front (N24).
    pub imports: imports::Imports,
    /// The last copy, for the imports a paste of it needs (N24).
    pub copied: Option<imports::carried::Copied>,
}

/// What the part keeps for the tab of a document.
#[derive(Default)]
pub struct InTab {
    pub imports: imports::OfTab,
}

pub(super) const PART: Part = Part {
    name: "source",
    strings: include_str!("../../../locales/editor/source.en.toml"),
    contributions,
    run,
    key: |s, event, _| imports::key(&mut s.editor, event),
    poll: |s, _, tx| source::poll(s, tx),
    text_changed: imports::text_changed,
    caret_moved: imports::caret_moved,
    overlay: imports::view::view,
    ..Part::NONE
};

/// The commands with the keys of their titles.
const COMMANDS: [(&str, &str); 3] = [
    (
        imports::TOGGLE_HINTS,
        "editor.source.commands.toggle_import_hints",
    ),
    (
        imports::REMOVE_UNUSED,
        "editor.source.commands.remove_unused_imports",
    ),
    (imports::SORT, "editor.source.commands.sort_imports"),
];

/// The settings that are on or off, with what they are without a word of the person.
const SWITCHES: [(&str, bool, &str); 3] = [
    (imports::HINTS, true, "editor.source.settings.import_hints"),
    (
        imports::ON_THE_FLY,
        false,
        "editor.source.settings.on_the_fly",
    ),
    (
        imports::carried::ON_PASTE,
        true,
        "editor.source.settings.imports_on_paste",
    ),
];

fn contributions() -> Vec<Contribution> {
    let commands = COMMANDS.map(|(id, title)| {
        Command {
            id: id.into(),
            title_key: title.into(),
            condition: Some(key_contexts::EDITOR.into()),
            parameters: Vec::new(),
        }
        .into()
    });
    let switches = SWITCHES.map(|(key, default, description)| {
        Setting {
            key: key.into(),
            kind: ValueKind::Boolean,
            default: Value::Boolean(default),
            description_key: description.into(),
            choices: Vec::new(),
            program: false,
        }
        .into()
    });
    commands.into_iter().chain(switches).collect()
}

fn run(
    s: &mut State,
    command: &str,
    _args: &[Argument],
    _tx: &mut Tx,
) -> Option<Result<(), ApiError>> {
    match command {
        imports::TOGGLE_HINTS => settings::toggle(s, imports::HINTS),
        imports::REMOVE_UNUSED => {
            let tool = t!("editor.source.commands.remove_unused_imports").into_owned();
            tools::make_of_the_file(&mut s.editor, tool, "Remove Unused Imports");
        }
        imports::SORT => {
            let tool = t!("editor.source.commands.sort_imports").into_owned();
            tools::make_of_the_file(&mut s.editor, tool, "Sort Imports");
        }
        _ => return None,
    }
    Some(Ok(()))
}
