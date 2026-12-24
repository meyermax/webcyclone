//! The look of the completion list, what is put in after a choice, the templates (E20, E21, E41, E43, E44, E46–E48,
//! docs/decisions/0181).

use rune::{Key, KeyEvent, TextDecoration, Tx};
use webcyclone_core::{
    SettingsLayer,
    api::{
        commands::{Argument, Command},
        errors::ApiError,
        manifest::Contribution,
        settings::Setting,
        values::{Value, ValueKind},
    },
};

use super::Part;
use crate::{
    editor::{
        Editor, Tab,
        completion::{
            self,
            words::{self, EXPAND_WORD, EXPAND_WORD_BACK},
        },
        language::{ACCEPT_BY_CHARACTERS, SHOW_DOCUMENTATION, SORT_BY_NAME},
        templates::stops::Stops,
    },
    key_contexts,
    window::State,
};

/// What the part keeps for the window.
#[derive(Default)]
pub struct InWindow {
    /// The word of Alt+/ that is in the text now (E43).
    pub word: Option<words::Shown>,
}

/// What the part keeps for the tab of a document.
#[derive(Default)]
pub struct InTab {
    /// The places of what was put in, for Tab (E21, E48).
    pub stops: Stops,
}

pub(super) const PART: Part = Part {
    name: "completion",
    strings: include_str!("../../../locales/editor/completion.en.toml"),
    contributions,
    run,
    key,
    text_changed: |editor, id, _| completion::text_changed(editor, id),
    caret_moved: completion::caret_moved,
    decorations,
    ..Part::NONE
};

fn contributions() -> Vec<Contribution> {
    let command = |id: &str, title_key: &str| -> Contribution {
        Command {
            id: id.into(),
            title_key: title_key.into(),
            condition: Some(key_contexts::EDITOR.into()),
            parameters: Vec::new(),
        }
        .into()
    };
    let setting = |key: &str, default, description_key: &str| -> Contribution {
        Setting {
            key: key.into(),
            kind: ValueKind::Boolean,
            default: Value::Boolean(default),
            description_key: description_key.into(),
            choices: Vec::new(),
            program: false,
        }
        .into()
    };
    vec![
        command(EXPAND_WORD, "editor.completion.commands.expand_word"),
        command(
            EXPAND_WORD_BACK,
            "editor.completion.commands.expand_word_back",
        ),
        setting(
            SORT_BY_NAME,
            false,
            "editor.completion.settings.sort_by_name",
        ),
        setting(
            SHOW_DOCUMENTATION,
            true,
            "editor.completion.settings.documentation",
        ),
        setting(
            ACCEPT_BY_CHARACTERS,
            false,
            "editor.completion.settings.by_characters",
        ),
    ]
}

fn run(
    s: &mut State,
    command: &str,
    _args: &[Argument],
    _tx: &mut Tx,
) -> Option<Result<(), ApiError>> {
    match command {
        EXPAND_WORD => words::expand(&mut s.editor, true),
        EXPAND_WORD_BACK => words::expand(&mut s.editor, false),
        _ => return None,
    }
    Some(Ok(()))
}

fn key(s: &mut State, event: &KeyEvent, tx: &mut Tx) -> bool {
    // Alt with a character types another one on macOS (`÷` for Alt+/), which the field would take: the keymap sees it
    // first.
    let types = event.mods.alt && matches!(event.key, Key::Text(_));
    completion::key(&mut s.editor, event) || types && crate::palettes::on_key(s, event, tx)
}

fn decorations(s: &State, tab: &Tab) -> Vec<TextDecoration> {
    completion::decorations(tab, &s.look)
}
