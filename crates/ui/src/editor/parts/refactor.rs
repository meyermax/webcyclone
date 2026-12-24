//! The refactorings (stage N, docs/decisions/0187): the dialogs of Rename and Move of a file (N17), a name for an
//! expression (N18), Refactor This and what Rename asks (N46).

use webcyclone_core::api::{
    commands::Command,
    manifest::Contribution,
    menus::{Menu, MenuItem},
};

use super::Part;
use crate::{
    editor::{
        groups, plugin,
        refactor::{
            asked::{self, Dialog, MENU_GROUP},
            choice::{self, Choice},
            form::Form,
            form_view,
            in_place::{self, Naming, Word},
            introduce,
            symbol::Besides,
            this, view,
        },
    },
    key_contexts,
};

/// What the part keeps for the window.
#[derive(Default)]
pub struct InWindow {
    /// The dialog that is open.
    pub dialog: Option<Dialog>,
    /// The directory of the window Project that what is dragged is over (N17).
    pub drop_target: Option<String>,
    /// The list at the caret that a refactoring asks with (N18).
    pub choice: Option<Choice>,
    /// The word that declared the last variable (N18).
    pub word: Word,
    /// The dialog of a refactoring of the code (N46).
    pub form: Option<Form>,
    /// What the last Rename looked for besides the code (N46).
    pub besides: Besides,
}

/// What the part keeps for the tab of a document.
#[derive(Default)]
pub struct InTab {
    /// The new name that the person types (N18).
    pub naming: Option<Naming>,
}

pub(super) const PART: Part = Part {
    name: "refactor",
    strings: include_str!("../../../locales/editor/refactor.en.toml"),
    contributions,
    run: |s, command, _, _| {
        match command {
            introduce::VARIABLE => return Some(introduce::variable(s)),
            this::REFACTOR_THIS => return Some(this::this(s)),
            _ => {}
        }
        // Undo in the window Project: the last move of a file goes back, never a text that nobody looks at.
        let is_in_a_tool_window = crate::tool_windows::focused_context_keys(s).is_some();
        (command == plugin::UNDO && is_in_a_tool_window).then(|| {
            groups::undo_the_move(&mut s.editor);
            Ok(())
        })
    },
    key: |s, event, _| {
        choice::key(s, event)
            || in_place::key(&mut s.editor, event)
            || groups::undo_key(&mut s.editor, event)
    },
    poll: |s, _, _| {
        asked::poll(&mut s.editor);
        false
    },
    closed: |editor, _| choice::close(editor),
    came_to_the_front: |editor, _| choice::close(editor),
    text_changed: |editor, id, _| {
        choice::close(editor);
        if let Some(tab) = editor.tab_mut(id) {
            in_place::follow(tab);
        }
    },
    caret_moved: |editor, id| {
        choice::caret_moved(editor, id);
        if let Some(tab) = editor.tab_mut(id) {
            in_place::follow(tab);
        }
    },
    highlights: choice::highlights,
    overlay: |s, cx| {
        let over = [
            view::overlay(s),
            form_view::overlay(s),
            choice::overlay(s, cx),
            in_place::overlay(s, cx),
        ];
        over.into_iter().flatten().collect()
    },
    ..Part::NONE
};

/// The refactorings of the code at the caret, with their orders in the menu. The commands of the files are done by the
/// core and are contributed by `refactor::asked`.
fn contributions() -> Vec<Contribution> {
    let commands = [
        (
            this::REFACTOR_THIS,
            "editor.refactor.commands.refactor_this",
            15,
        ),
        (
            introduce::VARIABLE,
            "editor.refactor.commands.introduce_variable",
            30,
        ),
    ];
    let contributed = commands.into_iter().flat_map(|(id, title, order)| {
        let command = Command {
            id: id.into(),
            title_key: title.into(),
            condition: Some(key_contexts::EDITOR.into()),
            parameters: Vec::new(),
        };
        let item = MenuItem {
            command: id.into(),
            menu: Menu::Editor,
            group: MENU_GROUP,
            order,
        };
        [Contribution::from(command), Contribution::from(item)]
    });
    contributed.collect()
}
