//! The actions of the reference that the keyboard cannot do without (UI-1, UI-2, UI-3; finding 5 of the
//! review of stage 2): the next and the previous tab, the split before, the Switcher, a closed tab again,
//! and the tool windows hidden and back. By the keys of the default keymap, except the splits, which have
//! none (`keymap.rs`, `WITHOUT_SHORTCUT`).

use gpui_kit::{Modifiers, TestAppContext, test::TestEventExt as _};
use webcyclone_editor::{CLOSE_TAB, PROBLEMS_WINDOW};
use webcyclone_ui::{
    HIDE_ACTIVE_TOOL_WINDOW, HIDE_ALL_TOOL_WINDOWS, JUMP_TO_LAST_TOOL_WINDOW, NEXT_SPLIT, NEXT_TAB,
    PREVIOUS_SPLIT, PREVIOUS_TAB, SPLIT_AND_MOVE_DOWN,
    navigation::{REOPEN_CLOSED_TAB, SWITCHER},
};

use crate::support::{
    AFTER_FILE, BEFORE_FILE, CLOSED_FILE, FILE, HAS_TREE, NOTES_FILE, Place, Profile, Running,
    THIRD_FILE, TREE,
};

/// Where the tabs are in the place of the editor: `*` in front of its split, `!` current.
const START: &str = "[src/notes.txt src/before.txt src/main.ts*! src/after.txt] | [src/third.txt*]";

fn current(running: &Running) -> Option<String> {
    running.place().map(|(document, _)| document)
}

/// UI-3: the next and the previous tab of the split, around its ends; the focus is in the editor.
#[gpui_kit::test]
fn ui3_the_next_and_the_previous_tab_go_around_the_split(cx: &mut TestAppContext) {
    let running = Place::Editor.start(&Profile::new(), cx);
    assert_eq!(running.layout(), START);
    running.press_shortcut(NEXT_TAB);
    assert_eq!(current(&running).as_deref(), Some(AFTER_FILE));
    running.press_shortcut(NEXT_TAB);
    assert_eq!(
        current(&running).as_deref(),
        Some(NOTES_FILE),
        "around the end"
    );
    running.press_shortcut(PREVIOUS_TAB);
    running.press_shortcut(PREVIOUS_TAB);
    assert_eq!(current(&running).as_deref(), Some(FILE));
    running.press_shortcut(PREVIOUS_TAB);
    assert_eq!(current(&running).as_deref(), Some(BEFORE_FILE));
    assert!(
        running.context().contains("editor"),
        "the editor has the focus"
    );
}

/// UI-3: with three splits the one before is another one than the next.
#[gpui_kit::test]
fn ui3_the_split_before_is_another_one_than_the_next(cx: &mut TestAppContext) {
    let running = Place::Editor.start(&Profile::new(), cx);
    running.execute(SPLIT_AND_MOVE_DOWN, Vec::new());
    let layout =
        "([src/notes.txt src/before.txt src/after.txt*] / [src/main.ts*!]) | [src/third.txt*]";
    assert_eq!(running.layout(), layout);
    running.execute(NEXT_SPLIT, Vec::new());
    assert_eq!(current(&running).as_deref(), Some(THIRD_FILE));
    running.execute(PREVIOUS_SPLIT, Vec::new());
    assert_eq!(current(&running).as_deref(), Some(FILE));
    running.execute(PREVIOUS_SPLIT, Vec::new());
    assert_eq!(
        current(&running).as_deref(),
        Some(AFTER_FILE),
        "the split above"
    );
}

/// The rows of the Switcher and the highlighted one, if it is open.
fn switcher(running: &Running) -> Option<(Vec<String>, Option<String>)> {
    let palette = running.navigation_palette()?;
    assert_eq!(palette.name, "Switcher");
    let rows = palette.rows.into_iter().map(|row| row.label).collect();
    let (_, highlighted) = running.palette_of(webcyclone_ui::navigation::RECENT_FILES_ID)?;
    Some((rows, highlighted))
}

/// UI-3: Ctrl+Tab lists the open files, the current one first, and highlights the one before it; Tab with
/// Ctrl held goes down the list, letting Ctrl go opens the highlighted file.
#[gpui_kit::test]
fn ui3_the_switcher_goes_to_the_file_before_when_ctrl_is_let_go(cx: &mut TestAppContext) {
    let running = Place::Editor.start(&Profile::new(), cx);
    let ctrl = Modifiers {
        control: true,
        ..Modifiers::default()
    };
    running.update(|window, cx| window.change_modifiers(ctrl, cx));
    running.press_shortcut(SWITCHER);
    let (rows, highlighted) = switcher(&running).expect("the Switcher is open");
    assert_eq!(rows[0], FILE, "{rows:?}");
    assert_eq!(rows.len(), 5, "the open files only: {rows:?}");
    assert!(!rows.contains(&CLOSED_FILE.to_owned()), "{rows:?}");
    assert_eq!(highlighted.as_deref(), Some(rows[1].as_str()));
    running.press_shortcut(SWITCHER);
    let (_, highlighted) = switcher(&running).unwrap();
    assert_eq!(highlighted.as_deref(), Some(rows[2].as_str()), "Tab again");
    running.update(|window, cx| window.change_modifiers(Modifiers::default(), cx));
    running.settle();
    assert_eq!(switcher(&running), None, "closed");
    assert_eq!(current(&running).as_deref(), Some(rows[2].as_str()));

    // From Find Action Ctrl is not held: letting another key go opens nothing, Enter does.
    running.run_from_palette("Switcher");
    let shift = Modifiers {
        shift: true,
        ..Modifiers::default()
    };
    running.update(|window, cx| window.change_modifiers(shift, cx));
    running.update(|window, cx| window.change_modifiers(Modifiers::default(), cx));
    running.settle();
    let (_, highlighted) = switcher(&running).expect("still open");
    running.press("enter");
    assert_eq!(switcher(&running), None);
    assert_eq!(current(&running), highlighted);
}

/// UI-3, UI-8: Ctrl+Shift+Tab goes up the Switcher: it opens with the last file highlighted, Tab with Ctrl and
/// Shift held goes up, Tab with only Ctrl down again, letting Ctrl go opens the file. With the projects as tabs
/// of macOS, Show Previous Tab of the system has these keys too, and the keys of the window come first: without
/// the binding it would switch the project.
#[gpui_kit::test]
fn ui3_ctrl_shift_tab_goes_up_the_switcher(cx: &mut TestAppContext) {
    let running = Place::Editor.start(&Profile::new(), cx);
    let held = |shift: bool| Modifiers {
        control: true,
        shift,
        ..Modifiers::default()
    };
    running.update(|window, cx| window.change_modifiers(held(true), cx));
    running.press("ctrl-shift-tab");
    let (rows, highlighted) = switcher(&running).expect("the Switcher is open");
    assert_eq!(rows[0], FILE, "{rows:?}");
    let last = rows.len() - 1;
    assert_eq!(
        highlighted.as_deref(),
        Some(rows[last].as_str()),
        "the last file"
    );
    running.press("ctrl-shift-tab");
    let (_, highlighted) = switcher(&running).unwrap();
    assert_eq!(highlighted.as_deref(), Some(rows[last - 1].as_str()), "up");
    running.update(|window, cx| window.change_modifiers(held(false), cx));
    running.press("ctrl-tab");
    let (_, highlighted) = switcher(&running).unwrap();
    assert_eq!(
        highlighted.as_deref(),
        Some(rows[last].as_str()),
        "down again"
    );
    running.update(|window, cx| window.change_modifiers(held(true), cx));
    running.press("ctrl-shift-tab");
    running.update(|window, cx| window.change_modifiers(Modifiers::default(), cx));
    running.settle();
    assert_eq!(switcher(&running), None, "closed");
    assert_eq!(current(&running).as_deref(), Some(rows[last - 1].as_str()));
}

/// UI-3: Reopen Closed Tab opens the tab that was closed last, where its caret was; then the one before.
#[gpui_kit::test]
fn ui3_a_closed_tab_opens_again_where_its_caret_was(cx: &mut TestAppContext) {
    let running = Place::Editor.start(&Profile::new(), cx);
    running.open_place(AFTER_FILE, 0, 4);
    let path = vec![webcyclone_core::api::commands::Argument::new(
        "path", AFTER_FILE,
    )];
    running.execute(CLOSE_TAB, path);
    assert!(running.tab(AFTER_FILE).is_none());
    running.execute(REOPEN_CLOSED_TAB, Vec::new());
    assert_eq!(current(&running).as_deref(), Some(AFTER_FILE));
    assert_eq!(running.place().unwrap().1, 4, "where the caret was");
    running.execute(REOPEN_CLOSED_TAB, Vec::new());
    assert_eq!(
        current(&running).as_deref(),
        Some(CLOSED_FILE),
        "the one closed before"
    );
    let open = running.layout();
    running.execute(REOPEN_CLOSED_TAB, Vec::new());
    assert_eq!(running.layout(), open, "nothing else was closed");
}

/// Whether a tool window is shown.
fn shown(running: &Running, id: &str) -> bool {
    running.rows(id).is_some()
}

/// UI-2: Shift+Escape hides the tool window with the focus, else the one that had it last; F12 gives the
/// last one the focus again, shown if it was hidden; Hide All Tool Windows hides what is shown and the
/// next time shows it again.
#[gpui_kit::test]
fn ui2_tool_windows_are_hidden_and_come_back_by_the_keyboard(cx: &mut TestAppContext) {
    let running = Place::Editor.start(&Profile::new(), cx);
    // Problems had the focus last; the focus is in the editor.
    assert!(shown(&running, PROBLEMS_WINDOW));
    running.press_shortcut(HIDE_ACTIVE_TOOL_WINDOW);
    assert!(!shown(&running, PROBLEMS_WINDOW), "the last one");
    assert!(running.context().contains("editor"), "the focus stays");
    running.press_shortcut(JUMP_TO_LAST_TOOL_WINDOW);
    assert!(shown(&running, PROBLEMS_WINDOW));
    assert!(
        running.context().has_value("tool-window", PROBLEMS_WINDOW),
        "with the focus"
    );
    running.press_shortcut(HIDE_ACTIVE_TOOL_WINDOW);
    assert!(!shown(&running, PROBLEMS_WINDOW), "the one with the focus");
    assert!(running.context().contains("editor"), "the focus is back");

    running.press_shortcut(JUMP_TO_LAST_TOOL_WINDOW);
    running.press_shortcut(HIDE_ALL_TOOL_WINDOWS);
    assert!(!shown(&running, PROBLEMS_WINDOW));
    assert!(!HAS_TREE || !shown(&running, TREE));
    assert!(running.context().contains("editor"));
    running.press_shortcut(HIDE_ALL_TOOL_WINDOWS);
    assert!(shown(&running, PROBLEMS_WINDOW), "shown again");
    assert!(!HAS_TREE || shown(&running, TREE));
}
