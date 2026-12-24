//! The folding of the code, the marks and the menu of the numbers of the lines, the stripes of the errors and of the
//! scroll, the lines that stay at the top, the wrapping (E15–E18, E35–E40, E50, E51, docs/decisions/0180). What they do is
//! in `code_view`; here is where the editors call it.

use std::{ops::Range, sync::Arc};

use rune::{Cx, El, Key, KeyEvent, TextHighlight, Tx};
use webcyclone_core::api::{
    commands::{Argument, Command},
    errors::ApiError,
    manifest::Contribution,
    menus::{self, MenuItem},
    settings::{Setting, SettingChoice},
    values::{Value, ValueKind},
};

use super::Part;
use crate::{
    editor::{
        Editor, Tab,
        code_view::{
            corner::{self, Level},
            folding::{self, COMMANDS, view as folds},
            marks::{self, Marks},
            menu::{self, Menu},
            reading::{self, Reading},
            stripe::{self, Over},
            todo::{self, Todo},
            usages::{self, Usages},
        },
        follow_the_front,
        language::{ask::Question, tools::super_method},
        no_editor, sight,
        structure::Structure,
        text, words,
    },
    key_contexts::EDITOR,
    window::State,
};

/// What the part keeps for the window.
#[derive(Default)]
pub struct InWindow {
    /// What the threads read of the texts.
    pub(in crate::editor) reading: Option<Reading>,
    /// The placeholder under the pointer: its tab and what it hides.
    pub(in crate::editor) peek: Option<(u64, Range<usize>)>,
    /// The marks of the stripe under the pointer.
    pub(in crate::editor) over_the_stripe: Option<Over>,
    /// The menu of the corner or of the numbers of the lines, while it is open.
    pub(in crate::editor) menu: Option<Menu>,
}

/// What the part keeps for the tab of a document.
#[derive(Default)]
pub struct InTab {
    pub(in crate::editor) folding: folding::Folding,
    /// What is inside of what in a version of the text (`Tab::structure`).
    pub(in crate::editor) structure: Option<(u32, Arc<Structure>)>,
    pub(in crate::editor) usages: Usages,
    /// The marks of inheritance.
    pub(in crate::editor) marks: Marks,
    /// The notes TODO in the comments.
    pub(in crate::editor) todos: Vec<Todo>,
    /// How many of its problems the file shows.
    pub(in crate::editor) level: Level,
    /// The thread that reads the text, while it does.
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
    highlights,
    overlay,
    ..Part::NONE
};

fn contributions() -> Vec<Contribution> {
    let commands = COMMANDS.iter().map(|(id, title, _)| (*id, *title));
    let commands = commands.chain(usages::COMMANDS);
    let commands = commands.chain([(
        corner::CHANGE_LEVEL,
        "editor.code_view.commands.change_highlighting_level",
    )]);
    let commands = commands.chain([(
        marks::GO_TO_SUPER_METHOD,
        "editor.code_view.commands.go_to_super_method",
    )]);
    let commands = commands.map(|(id, title)| {
        Command {
            id: id.into(),
            title_key: title.into(),
            condition: Some(EDITOR.to_owned()),
            parameters: Vec::new(),
        }
        .into()
    });
    let choices = |choices: &[(&str, &str)]| -> Vec<SettingChoice> {
        let choices = choices.iter().map(|(choice, title)| SettingChoice {
            value: Value::Text((*choice).into()),
            title_key: (*title).into(),
        });
        choices.collect()
    };
    let setting = |key: &str,
                   default: Value,
                   description: &str,
                   choices: Vec<SettingChoice>|
     -> Contribution {
        Setting {
            key: key.into(),
            kind: match default {
                Value::Boolean(_) => ValueKind::Boolean,
                _ => ValueKind::Text,
            },
            default,
            description_key: description.into(),
            choices,
            program: false,
        }
        .into()
    };
    let switch =
        |key, default, description| setting(key, Value::Boolean(default), description, Vec::new());
    let settings = [
        setting(
            folds::ARROWS,
            Value::Text(folds::ON_HOVER.into()),
            "editor.code_view.settings.folding_arrows",
            choices(&[
                (folds::ON_HOVER, "editor.code_view.choices.on_hover"),
                (folds::ALWAYS, "editor.code_view.choices.always"),
            ]),
        ),
        switch(
            folds::BOTTOM_ARROWS,
            false,
            "editor.code_view.settings.folding_bottom_arrows",
        ),
        switch(
            folds::HEADER,
            true,
            "editor.code_view.settings.fold_file_header",
        ),
        switch(
            folds::IMPORTS,
            true,
            "editor.code_view.settings.fold_imports",
        ),
        switch(
            folds::DOCUMENTATION,
            false,
            "editor.code_view.settings.fold_documentation",
        ),
        switch(
            folds::FUNCTIONS,
            false,
            "editor.code_view.settings.fold_method_bodies",
        ),
        switch(
            folds::CUSTOMS,
            false,
            "editor.code_view.settings.fold_custom_regions",
        ),
        switch(
            usages::OF_THE_NAME,
            true,
            "editor.code_view.settings.highlight_usages",
        ),
        switch(
            usages::OF_THE_SELECTION,
            true,
            "editor.code_view.settings.highlight_selected_text",
        ),
        switch(
            marks::MARKS,
            true,
            "editor.code_view.settings.inheritance_marks",
        ),
        switch(
            corner::COMPACT,
            false,
            "editor.code_view.settings.compact_problems_widget",
        ),
        setting(
            corner::NEXT_PROBLEM,
            Value::Text(corner::BY_POSITION.into()),
            "editor.code_view.settings.next_problem",
            choices(&[
                (corner::BY_POSITION, "editor.code_view.choices.all"),
                (corner::BY_SEVERITY, "editor.code_view.choices.most_severe"),
            ]),
        ),
    ];
    // After Go to Type Declaration, as in the reference.
    let item = MenuItem {
        command: marks::GO_TO_SUPER_METHOD.into(),
        menu: menus::Menu::Editor,
        group: 70,
        order: 40,
    };
    commands.chain(settings).chain([item.into()]).collect()
}

fn run(
    s: &mut State,
    command: &str,
    _args: &[Argument],
    _tx: &mut Tx,
) -> Option<Result<(), ApiError>> {
    if usages::COMMANDS.iter().any(|(id, _)| *id == command) {
        if s.editor.front().is_none() {
            return Some(Err(no_editor(command)));
        }
        match command {
            usages::HIGHLIGHT => usages::keep(&mut s.editor),
            _ => usages::go(&mut s.editor, command == usages::NEXT),
        }
        return Some(Ok(()));
    }
    if command == corner::CHANGE_LEVEL {
        if s.editor.front().is_none() {
            return Some(Err(no_editor(command)));
        }
        corner::open_menu(s, None);
        return Some(Ok(()));
    }
    if command == marks::GO_TO_SUPER_METHOD {
        if s.editor.front().is_none() {
            return Some(Err(no_editor(command)));
        }
        if s.editor.dirty {
            follow_the_front(&mut s.editor);
        }
        super_method::go(&mut s.editor);
        return Some(Ok(()));
    }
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

/// The keys of the open menu. Backspace and Delete beside a placeholder unfold it first: the field would take all of the
/// hidden text. Escape gives up the usages that Highlight Usages in File keeps.
fn key(s: &mut State, event: &KeyEvent, tx: &mut Tx) -> bool {
    if menu::key(s, event, tx) {
        return true;
    }
    if event.key == Key::Escape {
        let front = s.editor.front_mut();
        let front = front.filter(|tab| !tab.edit.has_extra_carets());
        return front.is_some_and(|tab| tab.parts.code_view.usages.forget());
    }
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
    reading::poll(&mut s.editor, &bell, now, tx)
}

fn edited(tab: &mut Tab, change: &text::Change) {
    let of_the_tab = &mut tab.parts.code_view;
    of_the_tab.folding.edited(change, &tab.snapshot, &tab.edit);
    of_the_tab.usages.edited(&change.into());
    of_the_tab.marks.edited(&change.into());
    todo::edited(&mut of_the_tab.todos, &change.into());
    of_the_tab.read_at = None;
}

fn highlights(s: &State, tab: &Tab) -> Vec<TextHighlight> {
    let line = s.code_font.style().line_px();
    let height = s.editor.height.points();
    let in_sight = words::in_sight(tab, &tab.rows(), line, height);
    usages::highlights(tab, &s.look, &in_sight)
}

fn overlay(s: &State, _cx: &mut Cx<State>) -> Vec<El> {
    let over = [folds::peek(s), stripe::overlay(s), menu::overlay(s)];
    over.into_iter().flatten().collect()
}

impl Editor {
    /// What the part keeps for the tab in front, for the tests.
    #[cfg(test)]
    pub(in crate::editor) fn front_folding(&self) -> &folding::Folding {
        &self.front().expect("a tab").parts.code_view.folding
    }

    #[cfg(test)]
    pub(in crate::editor) fn front_usages(&self) -> &Usages {
        &self.front().expect("a tab").parts.code_view.usages
    }
}
