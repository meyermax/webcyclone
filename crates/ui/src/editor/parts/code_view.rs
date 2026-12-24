//! The folding of the code, the marks and the menu of the numbers of the lines, the stripes of the errors and of the
//! scroll, the lines that stay at the top, the wrapping (E15–E18, E35–E40, E50, E51, docs/decisions/0180). What they do is
//! in `code_view`; here is where the editors call it.

use std::ops::Range;

use rune::{Cx, El, Key, KeyEvent, Tx};
use webcyclone_core::api::{
    commands::{Argument, Command},
    errors::ApiError,
    manifest::Contribution,
    settings::{Setting, SettingChoice},
    values::{Value, ValueKind},
};

use super::Part;
use crate::{
    editor::{
        Editor, Tab,
        code_view::folding::{self, COMMANDS, Reading, view as folds},
        follow_the_front,
        language::ask::Question,
        no_editor, sight, text,
    },
    key_contexts::EDITOR,
    window::State,
};

/// What the part keeps for the window.
#[derive(Default)]
pub struct InWindow {
    /// What the threads read of the texts for the folding.
    pub(in crate::editor) reading: Option<Reading>,
    /// The placeholder under the pointer: its tab and what it hides.
    pub(in crate::editor) peek: Option<(u64, Range<usize>)>,
}

/// What the part keeps for the tab of a document.
#[derive(Default)]
pub struct InTab {
    pub(in crate::editor) folding: folding::Folding,
    /// The thread that reads the text for the folding, while it does.
    pub(in crate::editor) question: Option<Question>,
    /// When the text is read again: a while after the last edit.
    pub(in crate::editor) read_at: Option<f64>,
}

pub(super) const PART: Part = Part {
    name: "code_view",
    strings: include_str!("../../../locales/editor/code_view.en.toml"),
    contributions,
    run,
    key,
    poll,
    edited,
    overlay,
    ..Part::NONE
};

fn contributions() -> Vec<Contribution> {
    let commands = COMMANDS.iter().map(|(id, name, _)| {
        Command {
            id: (*id).into(),
            title_key: format!("editor.code_view.commands.{name}"),
            condition: Some(EDITOR.to_owned()),
            parameters: Vec::new(),
        }
        .into()
    });
    let choices = [folds::ON_HOVER, folds::ALWAYS].map(|choice| SettingChoice {
        value: Value::Text(choice.into()),
        title_key: format!("editor.code_view.choices.{}", choice.replace('-', "_")),
    });
    let setting =
        |key: &str, default: Value, name: &str, choices: Vec<SettingChoice>| -> Contribution {
            Setting {
                key: key.into(),
                kind: match default {
                    Value::Boolean(_) => ValueKind::Boolean,
                    _ => ValueKind::Text,
                },
                default,
                description_key: format!("editor.code_view.settings.{name}"),
                choices,
                program: false,
            }
            .into()
        };
    let switch = |key, default, name| setting(key, Value::Boolean(default), name, Vec::new());
    let settings = [
        setting(
            folds::ARROWS,
            Value::Text(folds::ON_HOVER.into()),
            "folding_arrows",
            choices.to_vec(),
        ),
        switch(folds::BOTTOM_ARROWS, false, "folding_bottom_arrows"),
        switch(folds::HEADER, true, "fold_file_header"),
        switch(folds::IMPORTS, true, "fold_imports"),
        switch(folds::DOCUMENTATION, false, "fold_documentation"),
        switch(folds::FUNCTIONS, false, "fold_method_bodies"),
        switch(folds::CUSTOMS, false, "fold_custom_regions"),
    ];
    commands.chain(settings).collect()
}

fn run(
    s: &mut State,
    command: &str,
    _args: &[Argument],
    _tx: &mut Tx,
) -> Option<Result<(), ApiError>> {
    let (.., what) = COMMANDS.iter().find(|(id, ..)| *id == command)?;
    // The caret and the regions are the ones of the text as it is typed.
    if s.editor.dirty {
        follow_the_front(&mut s.editor);
    }
    let front = s.editor.front().map(|tab| (tab.id, tab.caret_line));
    let Some((id, line)) = front else {
        return Some(Err(no_editor(command)));
    };
    if folding::run(&mut s.editor, id, *what, line) {
        sight::want(&mut s.editor, id);
    }
    Some(Ok(()))
}

/// Backspace and Delete beside a placeholder unfold it first: the field would take all of the hidden text.
fn key(s: &mut State, event: &KeyEvent, _tx: &mut Tx) -> bool {
    if !matches!(event.key, Key::Backspace | Key::Delete) {
        return false;
    }
    let front = s.editor.front();
    if front.is_none_or(|tab| !tab.edit.has_replacements()) {
        return false;
    }
    if s.editor.dirty {
        follow_the_front(&mut s.editor);
    }
    if let Some(tab) = s.editor.front_mut() {
        let folding = &mut tab.parts.code_view.folding;
        folding.unfold_beside(&mut tab.edit, event.key == Key::Delete);
    }
    false
}

fn poll(s: &mut State, now: f64, tx: &mut Tx) -> bool {
    let bell = s.bell.clone();
    folding::poll(&mut s.editor, &bell, now, tx)
}

fn edited(tab: &mut Tab, change: &text::Change) {
    let of_the_tab = &mut tab.parts.code_view;
    of_the_tab.folding.edited(change, &tab.snapshot, &tab.edit);
    of_the_tab.read_at = None;
}

fn overlay(s: &State, _cx: &mut Cx<State>) -> Vec<El> {
    folds::peek(s).into_iter().collect()
}

impl Editor {
    /// What the part keeps for the tab in front, for the tests.
    #[cfg(test)]
    pub(in crate::editor) fn front_folding(&self) -> &folding::Folding {
        &self.front().expect("a tab").parts.code_view.folding
    }
}
