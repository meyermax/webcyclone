//! The actions of the editor are commands of the registry (ED-2, ED-3, ED-4, PL-5, UI-4,
//! docs/decisions/0029): each has a title for Find Action, the condition `editor`, keys in the keymaps of
//! the core, and runs in the main thread in the same keystroke (docs/decisions/0022). Some are items of the
//! menu of the editor.
//!
//! What gpui-kit does itself (the clipboard, undo, the carets above and below, indentation) is its own
//! action, dispatched to the field that has the focus or to the editor. The rest is
//! [`EditorTab`]'s.

use gpui_kit::{Action, App, Context, Entity, WeakEntity, Window};
use webcyclone_core::api::{
    commands::Command,
    manifest::Contribution,
    menus::{Menu, MenuItem},
};
use webcyclone_ui::{commands, key_contexts};

use gpui_kit::base::input as kit;

use crate::{
    tab::{EditorTab, Field},
    tabs::EditorTabs,
};

pub const UNDO: &str = "editor.undo";
pub const REDO: &str = "editor.redo";
pub const CUT: &str = "editor.cut";
pub const COPY: &str = "editor.copy";
pub const PASTE: &str = "editor.paste";
pub const SELECT_ALL: &str = "editor.select-all";
pub const FIND: &str = "editor.find";
pub const REPLACE: &str = "editor.replace";
pub const FIND_NEXT: &str = "editor.find-next";
pub const FIND_PREVIOUS: &str = "editor.find-previous";
pub const REPLACE_MATCH: &str = "editor.replace-match";
pub const REPLACE_ALL: &str = "editor.replace-all";
pub const EXTEND_SELECTION: &str = "editor.extend-selection";
pub const SHRINK_SELECTION: &str = "editor.shrink-selection";
pub const TOGGLE_COLUMN_SELECTION: &str = "editor.toggle-column-selection";
pub const SELECT_NEXT_OCCURRENCE: &str = "editor.select-next-occurrence";
pub const SELECT_ALL_OCCURRENCES: &str = "editor.select-all-occurrences";
pub const UNSELECT_OCCURRENCE: &str = "editor.unselect-occurrence";
pub const CLONE_CARET_ABOVE: &str = "editor.clone-caret-above";
pub const CLONE_CARET_BELOW: &str = "editor.clone-caret-below";
pub const FOLD: &str = "editor.fold";
pub const UNFOLD: &str = "editor.unfold";
pub const FOLD_ALL: &str = "editor.fold-all";
pub const UNFOLD_ALL: &str = "editor.unfold-all";
pub const FOLD_RECURSIVELY: &str = "editor.fold-recursively";
pub const UNFOLD_RECURSIVELY: &str = "editor.unfold-recursively";
pub const COMMENT_LINE: &str = "editor.comment-line";
pub const COMMENT_BLOCK: &str = "editor.comment-block";
pub const DUPLICATE_LINE: &str = "editor.duplicate-line";
pub const DELETE_LINE: &str = "editor.delete-line";
pub const MOVE_LINE_UP: &str = "editor.move-line-up";
pub const MOVE_LINE_DOWN: &str = "editor.move-line-down";
pub const MOVE_STATEMENT_UP: &str = "editor.move-statement-up";
pub const MOVE_STATEMENT_DOWN: &str = "editor.move-statement-down";
pub const JOIN_LINES: &str = "editor.join-lines";
pub const TOGGLE_CASE: &str = "editor.toggle-case";
pub const START_NEW_LINE: &str = "editor.start-new-line";
pub const START_NEW_LINE_BEFORE: &str = "editor.start-new-line-before";
pub const SPLIT_LINE: &str = "editor.split-line";
pub const GO_TO_LINE: &str = "editor.go-to-line";
pub const MATCH_BRACE: &str = "editor.match-brace";
pub const INDENT: &str = "editor.indent";
pub const UNINDENT: &str = "editor.unindent";
/// The changes against the base of version control (GIT-1) and the column of annotations (GIT-6):
/// `crate::changes`.
pub const NEXT_CHANGE: &str = "editor.next-change";
pub const PREVIOUS_CHANGE: &str = "editor.previous-change";
pub const REVERT_CHANGE: &str = "editor.revert-change";
pub const TOGGLE_ANNOTATIONS: &str = "editor.toggle-annotations";

type TabAction = fn(&mut EditorTab, &mut Window, &mut Context<EditorTab>);

/// What an action does.
#[derive(Clone, Copy)]
enum Run {
    /// Actions of gpui-kit to the text field of the tab that has the focus (of the find panel, Go to Line,
    /// the new name of Rename), else to the editor: what the keys of a field do in it.
    Field(fn() -> Box<dyn Action>),
    /// Actions of gpui-kit to the editor, one after another.
    Editor(&'static [fn() -> Box<dyn Action>]),
    Tab(TabAction),
    /// Of the search and Go to Line: works from the fields of their bars too.
    Bar(TabAction),
}

/// An action, its title in the strings of the crate and its place in the menu of the editor, if it has one:
/// the group and the order in it.
struct EditorAction {
    id: &'static str,
    title: &'static str,
    run: Run,
    menu: Option<(i32, i32)>,
}

const fn action(id: &'static str, title: &'static str, run: Run) -> EditorAction {
    EditorAction {
        id,
        title,
        run,
        menu: None,
    }
}

const fn in_menu(
    id: &'static str,
    title: &'static str,
    run: Run,
    group: i32,
    order: i32,
) -> EditorAction {
    EditorAction {
        id,
        title,
        run,
        menu: Some((group, order)),
    }
}

fn undo() -> Box<dyn Action> {
    Box::new(kit::Undo)
}
fn redo() -> Box<dyn Action> {
    Box::new(kit::Redo)
}
fn cut() -> Box<dyn Action> {
    Box::new(kit::Cut)
}
fn copy() -> Box<dyn Action> {
    Box::new(kit::Copy)
}
fn paste() -> Box<dyn Action> {
    Box::new(kit::Paste)
}
fn select_all() -> Box<dyn Action> {
    Box::new(kit::SelectAll)
}
fn cursor_above() -> Box<dyn Action> {
    Box::new(kit::AddCursorAbove)
}
fn cursor_below() -> Box<dyn Action> {
    Box::new(kit::AddCursorBelow)
}
fn line_end() -> Box<dyn Action> {
    Box::new(kit::MoveEnd)
}
fn enter() -> Box<dyn Action> {
    Box::new(kit::Enter {
        secondary: false,
        shift: false,
    })
}

/// The groups of the menu of the editor. The core has tens (`menus.wit`).
const CLIPBOARD: i32 = 10;
const SELECTION: i32 = 30;
const CODE: i32 = 40;
const FOLDING: i32 = 50;
const SEARCH: i32 = 60;

const ACTIONS: &[EditorAction] = &[
    action(UNDO, "actions.undo", Run::Field(undo)),
    action(REDO, "actions.redo", Run::Field(redo)),
    in_menu(CUT, "actions.cut", Run::Field(cut), CLIPBOARD, 10),
    in_menu(COPY, "actions.copy", Run::Field(copy), CLIPBOARD, 20),
    in_menu(PASTE, "actions.paste", Run::Field(paste), CLIPBOARD, 30),
    in_menu(
        SELECT_ALL,
        "actions.select_all",
        Run::Field(select_all),
        SELECTION,
        10,
    ),
    in_menu(
        FIND,
        "actions.find",
        Run::Bar(|tab, window, cx| tab.open_find(false, window, cx)),
        SEARCH,
        10,
    ),
    in_menu(
        REPLACE,
        "actions.replace",
        Run::Bar(|tab, window, cx| tab.open_find(true, window, cx)),
        SEARCH,
        20,
    ),
    action(
        FIND_NEXT,
        "actions.find_next",
        Run::Bar(|tab, window, cx| tab.find(true, window, cx)),
    ),
    action(
        FIND_PREVIOUS,
        "actions.find_previous",
        Run::Bar(|tab, window, cx| tab.find(false, window, cx)),
    ),
    action(
        REPLACE_MATCH,
        "actions.replace_match",
        Run::Bar(EditorTab::replace_match),
    ),
    action(
        REPLACE_ALL,
        "actions.replace_all",
        Run::Bar(EditorTab::replace_all),
    ),
    action(
        EXTEND_SELECTION,
        "actions.extend_selection",
        Run::Tab(EditorTab::extend_selection),
    ),
    action(
        SHRINK_SELECTION,
        "actions.shrink_selection",
        Run::Tab(EditorTab::shrink_selection),
    ),
    in_menu(
        TOGGLE_COLUMN_SELECTION,
        "actions.toggle_column_selection",
        Run::Tab(EditorTab::toggle_column_mode),
        SELECTION,
        20,
    ),
    action(
        SELECT_NEXT_OCCURRENCE,
        "actions.select_next_occurrence",
        Run::Tab(EditorTab::select_next_occurrence),
    ),
    action(
        SELECT_ALL_OCCURRENCES,
        "actions.select_all_occurrences",
        Run::Tab(EditorTab::select_all_occurrences),
    ),
    action(
        UNSELECT_OCCURRENCE,
        "actions.unselect_occurrence",
        Run::Tab(EditorTab::unselect_occurrence),
    ),
    action(
        CLONE_CARET_ABOVE,
        "actions.clone_caret_above",
        Run::Editor(&[cursor_above]),
    ),
    action(
        CLONE_CARET_BELOW,
        "actions.clone_caret_below",
        Run::Editor(&[cursor_below]),
    ),
    in_menu(FOLD, "actions.fold", Run::Tab(EditorTab::fold), FOLDING, 10),
    in_menu(
        UNFOLD,
        "actions.unfold",
        Run::Tab(EditorTab::unfold),
        FOLDING,
        20,
    ),
    in_menu(
        FOLD_ALL,
        "actions.fold_all",
        Run::Tab(EditorTab::fold_all),
        FOLDING,
        30,
    ),
    in_menu(
        UNFOLD_ALL,
        "actions.unfold_all",
        Run::Tab(EditorTab::unfold_all),
        FOLDING,
        40,
    ),
    action(
        FOLD_RECURSIVELY,
        "actions.fold_recursively",
        Run::Tab(EditorTab::fold_recursively),
    ),
    action(
        UNFOLD_RECURSIVELY,
        "actions.unfold_recursively",
        Run::Tab(EditorTab::unfold_recursively),
    ),
    in_menu(
        COMMENT_LINE,
        "actions.comment_line",
        Run::Tab(EditorTab::comment_line),
        CODE,
        10,
    ),
    in_menu(
        COMMENT_BLOCK,
        "actions.comment_block",
        Run::Tab(EditorTab::comment_block),
        CODE,
        20,
    ),
    action(
        DUPLICATE_LINE,
        "actions.duplicate_line",
        Run::Tab(EditorTab::duplicate),
    ),
    action(
        DELETE_LINE,
        "actions.delete_line",
        Run::Tab(EditorTab::delete_line),
    ),
    action(
        MOVE_LINE_UP,
        "actions.move_line_up",
        Run::Tab(|tab, window, cx| tab.move_lines(true, window, cx)),
    ),
    action(
        MOVE_LINE_DOWN,
        "actions.move_line_down",
        Run::Tab(|tab, window, cx| tab.move_lines(false, window, cx)),
    ),
    action(
        MOVE_STATEMENT_UP,
        "actions.move_statement_up",
        Run::Tab(|tab, window, cx| tab.move_statement(true, window, cx)),
    ),
    action(
        MOVE_STATEMENT_DOWN,
        "actions.move_statement_down",
        Run::Tab(|tab, window, cx| tab.move_statement(false, window, cx)),
    ),
    action(
        JOIN_LINES,
        "actions.join_lines",
        Run::Tab(EditorTab::join_lines),
    ),
    action(
        TOGGLE_CASE,
        "actions.toggle_case",
        Run::Tab(EditorTab::toggle_case),
    ),
    action(
        START_NEW_LINE,
        "actions.start_new_line",
        Run::Editor(&[line_end, enter]),
    ),
    action(
        START_NEW_LINE_BEFORE,
        "actions.start_new_line_before",
        Run::Tab(EditorTab::new_line_before),
    ),
    action(
        SPLIT_LINE,
        "actions.split_line",
        Run::Tab(EditorTab::split_line),
    ),
    action(
        GO_TO_LINE,
        "actions.go_to_line",
        Run::Bar(EditorTab::open_go_to_line),
    ),
    action(
        MATCH_BRACE,
        "actions.match_brace",
        Run::Tab(EditorTab::match_brace),
    ),
    in_menu(
        INDENT,
        "actions.indent",
        Run::Tab(|tab, window, cx| tab.indent(false, window, cx)),
        CODE,
        30,
    ),
    in_menu(
        UNINDENT,
        "actions.unindent",
        Run::Tab(|tab, window, cx| tab.indent(true, window, cx)),
        CODE,
        40,
    ),
    action(
        NEXT_CHANGE,
        "actions.next_change",
        Run::Tab(|tab, window, cx| tab.go_to_change(true, window, cx)),
    ),
    action(
        PREVIOUS_CHANGE,
        "actions.previous_change",
        Run::Tab(|tab, window, cx| tab.go_to_change(false, window, cx)),
    ),
    action(
        REVERT_CHANGE,
        "actions.revert_change",
        Run::Tab(EditorTab::revert_change),
    ),
    action(
        TOGGLE_ANNOTATIONS,
        "actions.toggle_annotations",
        Run::Tab(EditorTab::toggle_annotations),
    ),
];

/// The commands and the items of the menu of the editor, for the manifest of the plugin `editor`.
pub(crate) fn contributions() -> Vec<Contribution> {
    let commands = ACTIONS.iter().map(|action| {
        Command {
            id: action.id.into(),
            title_key: action.title.into(),
            condition: Some(key_contexts::EDITOR.into()),
            parameters: Vec::new(),
        }
        .into()
    });
    let items = ACTIONS.iter().filter_map(|action| {
        let (group, order) = action.menu?;
        let item = MenuItem {
            command: action.id.into(),
            menu: Menu::Editor,
            group,
            order,
        };
        Some(item.into())
    });
    commands.chain(items).collect()
}

/// Whether the command is an action of this module.
pub(crate) fn is_editor_action(id: &str) -> bool {
    ACTIONS.iter().any(|action| action.id == id)
}

/// The ids of the actions, for the tests of the crate.
pub fn editor_actions() -> Vec<&'static str> {
    ACTIONS.iter().map(|action| action.id).collect()
}

/// Says what the actions do in the main thread. They work in the tab that has the focus, else in the one
/// of the active document.
pub(crate) fn add_commands(tabs: &Entity<EditorTabs>, cx: &mut App) {
    let here = tabs.read(cx).services().window;
    for action in ACTIONS {
        let tabs = tabs.downgrade();
        let run = action.run;
        let command = move |_, window: &mut Window, cx: &mut App| {
            let tab = tabs
                .upgrade()
                .and_then(|tabs| tabs.read(cx).tab_for_action(window, cx));
            if let Some(tab) = tab {
                run_in(&tab, run, window, cx);
            }
            // An action that went to an element and was not handled there must not go on to the handler of
            // the command: it would run the command a second time.
            cx.stop_propagation();
            Ok(())
        };
        commands::add_window_command(here, action.id, command, cx);
    }
}

/// A key that the user presses in a field of a tab is for the field: the text actions work in it, the
/// actions of the search and Go to Line in their own bars, and the rest leave the key to the field, whose
/// own keys they may be (Cmd+Backspace deletes to the start of its line). The document does not change
/// while the user types in a field. A command from a palette or the menu is not a key: it works in the
/// document.
fn run_in(tab: &Entity<EditorTab>, run: Run, window: &mut Window, cx: &mut App) {
    let field = tab.read(cx).focused_field(window, cx);
    let for_the_field = match (&run, &field) {
        (Run::Field(_), _) | (_, None) => false,
        (Run::Bar(_), Some(Field::Bar(_))) => false,
        (Run::Editor(_) | Run::Tab(_) | Run::Bar(_), Some(_)) => commands::handles_key(cx),
    };
    if for_the_field {
        return commands::pass_key(cx);
    }
    match run {
        Run::Field(action) => {
            let target = match field {
                Some(field) => field.focus_handle().clone(),
                None => tab.read(cx).editor_focus_handle(cx),
            };
            target.dispatch_action(action().as_ref(), window, cx);
        }
        Run::Editor(actions) => {
            let target = tab.read(cx).editor_focus_handle(cx);
            for action in actions {
                target.dispatch_action(action().as_ref(), window, cx);
            }
        }
        Run::Tab(action) | Run::Bar(action) => tab.update(cx, |tab, cx| action(tab, window, cx)),
    }
}

/// Whether a key of a command that works on the document is pressed in a field of a tab: it is the field's
/// then (see [`run_in`]).
pub(crate) fn key_is_for_a_field(tabs: &WeakEntity<EditorTabs>, window: &Window, cx: &App) -> bool {
    if !commands::handles_key(cx) {
        return false;
    }
    let Some(tabs) = tabs.upgrade() else {
        return false;
    };
    let tab = tabs.read(cx).tab_for_action(window, cx);
    tab.is_some_and(|tab| tab.read(cx).focused_field(window, cx).is_some())
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;

    /// UI-4: every action has its own id and title, the titles are in the strings, and the items of the
    /// menu have their own places.
    #[test]
    fn ui4_the_actions_have_their_own_ids_titles_and_places_in_the_menu() {
        let strings: toml::Table = include_str!("../locales/en.toml").parse().unwrap();
        let mut ids = BTreeSet::new();
        let mut titles = BTreeSet::new();
        let mut places = BTreeSet::new();
        for action in ACTIONS {
            assert!(ids.insert(action.id), "{}", action.id);
            let (section, key) = action.title.split_once('.').unwrap();
            let title = strings[section][key].as_str().unwrap();
            assert!(titles.insert(title), "{title}");
            if let Some(place) = action.menu {
                assert!(places.insert(place), "{place:?}");
            }
            assert!(action.id.starts_with("editor."), "{}", action.id);
        }
        let menu = contributions()
            .into_iter()
            .filter(|contribution| matches!(contribution, Contribution::MenuItem(_)));
        assert_eq!(menu.count(), places.len());
        assert!(places.len() >= 10);
    }
}
