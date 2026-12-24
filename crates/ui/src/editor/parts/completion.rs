//! The look of the completion list, what is put in after a choice, the templates (E20, E21, E41, E43, E44, E46–E48,
//! docs/decisions/0181).

use rune::{Key, KeyEvent, TextDecoration, Tx};
use webcyclone_core::api::{
    commands::{Argument, Command, Parameter},
    dialogs::TextPrompt,
    errors::ApiError,
    manifest::Contribution,
    settings::{Setting, SettingChoice},
    values::{Value, ValueKind},
};

use super::Part;
use crate::{
    editor::{
        Tab,
        completion::{
            self, live,
            matching::TYPE_MATCHING,
            own::{POSTFIX_COMPLETION, POSTFIX_KEY},
            parents::METHOD_BODIES,
            user::{self, User},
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
    /// The templates of the person and of the program (E47, E48).
    pub user: User,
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
    poll,
    text_changed: |editor, id, _| completion::text_changed(editor, id),
    caret_moved: completion::caret_moved,
    decorations,
    ..Part::NONE
};

fn contributions() -> Vec<Contribution> {
    let mut all: Vec<Contribution> = Vec::new();
    for (id, title) in [
        (TYPE_MATCHING, "editor.completion.commands.type_matching"),
        (EXPAND_WORD, "editor.completion.commands.expand_word"),
        (
            EXPAND_WORD_BACK,
            "editor.completion.commands.expand_word_back",
        ),
        (
            live::INSERT,
            "editor.completion.commands.insert_live_template",
        ),
        (
            live::SURROUND,
            "editor.completion.commands.surround_with_live_template",
        ),
        (
            live::SAVE_AS,
            "editor.completion.commands.save_as_live_template",
        ),
        (
            live::EDIT_FILE,
            "editor.completion.commands.edit_live_templates",
        ),
    ] {
        // What the field of the abbreviation gives.
        let name = Parameter {
            name: live::TEXT.into(),
            kind: ValueKind::Text,
            required: false,
        };
        let is_everywhere = id == live::EDIT_FILE;
        let command = Command {
            id: id.into(),
            title_key: title.into(),
            condition: (!is_everywhere).then(|| key_contexts::EDITOR.into()),
            parameters: Vec::from_iter((id == live::SAVE_AS).then_some(name)),
        };
        all.push(command.into());
    }
    let prompt = TextPrompt {
        id: live::NAME.into(),
        title_key: "editor.completion.save.title".into(),
        placeholder_key: Some("editor.completion.save.placeholder".into()),
        command: live::SAVE_AS.into(),
    };
    all.push(prompt.into());
    for (key, default, description) in [
        (
            SORT_BY_NAME,
            false,
            "editor.completion.settings.sort_by_name",
        ),
        (
            SHOW_DOCUMENTATION,
            true,
            "editor.completion.settings.documentation",
        ),
        (
            ACCEPT_BY_CHARACTERS,
            false,
            "editor.completion.settings.by_characters",
        ),
        (
            POSTFIX_COMPLETION,
            true,
            "editor.completion.settings.postfix",
        ),
        (
            METHOD_BODIES,
            true,
            "editor.completion.settings.method_bodies",
        ),
    ] {
        let setting = Setting {
            key: key.into(),
            kind: ValueKind::Boolean,
            default: Value::Boolean(default),
            description_key: description.into(),
            choices: Vec::new(),
            program: false,
        };
        all.push(setting.into());
    }
    let key = |(key, title): (&str, &str)| SettingChoice {
        value: Value::Text(key.into()),
        title_key: title.into(),
    };
    let setting = Setting {
        key: POSTFIX_KEY.into(),
        kind: ValueKind::Text,
        default: Value::Text("tab".into()),
        description_key: "editor.completion.settings.postfix_key".into(),
        choices: [
            ("tab", "editor.completion.keys.tab"),
            ("space", "editor.completion.keys.space"),
            ("enter", "editor.completion.keys.enter"),
        ]
        .map(key)
        .into(),
        program: false,
    };
    all.push(setting.into());
    all
}

fn run(
    s: &mut State,
    command: &str,
    args: &[Argument],
    _tx: &mut Tx,
) -> Option<Result<(), ApiError>> {
    match command {
        TYPE_MATCHING => completion::type_matching(&mut s.editor),
        EXPAND_WORD => words::expand(&mut s.editor, true),
        EXPAND_WORD_BACK => words::expand(&mut s.editor, false),
        live::INSERT => live::insert(&mut s.editor),
        live::SURROUND => live::surround(&mut s.editor),
        live::SAVE_AS => return Some(live::save_as(s, args)),
        live::EDIT_FILE => return Some(live::edit_file(s)),
        _ => return None,
    }
    Some(Ok(()))
}

/// The templates of the person are read as soon as the window has a project, and again when their file changes.
fn poll(s: &mut State, _now: f64, _tx: &mut Tx) -> bool {
    let Some(project) = &s.project else {
        return false;
    };
    let user = &mut s.editor.parts.completion.user;
    if !user.is_watched()
        && let Some(paths) = &project.user
    {
        user.watch(user::path(paths.config_dir()), &project.runtime, &s.bell);
    }
    user.poll(&project.messages)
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
