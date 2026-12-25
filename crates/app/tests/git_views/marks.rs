//! The marks of the changes on the margin of the editor with the real plugin `git` (RS-2, GIT-1, GIT-3,
//! docs/decisions/0054, 0163): the base is HEAD, the keys of the default keymap, Show Diff of the panel of a change.

use std::ops::Range;

use rune::{Key, KeyEvent, Mods, Runtime};
use webcyclone_core::line_changes::Kind;
use webcyclone_ui::{
    State,
    editor::changes_view::{PANEL, SHOW_DIFF, bar_key},
    testing::{click, element, open_file, settle, wait_until},
};

use crate::git_views::kit::{FILE, HEAD, git, repository, window, write};

/// The second line changed, a line added after the fifth one.
fn text() -> String {
    HEAD.replace("let b;", "let B;")
        .replace("let e;\n", "let e;\nlet more;\n")
}

fn wait_for_marks(rt: &mut Runtime<State>, marks: &[(Range<usize>, Kind)]) {
    wait_until(rt, &format!("the marks are {marks:?}"), |s| {
        let tab = s.editor.named(FILE).expect("the tab");
        let groups = tab.changes.groups().iter();
        groups
            .map(|group| (group.new.clone(), group.kind()))
            .eq(marks.iter().cloned())
    });
    settle(rt, 2);
}

/// The keys of the changes of the default keymap: with Ctrl, Alt and Shift.
fn press(rt: &mut Runtime<State>, key: Key) {
    let mods = Mods {
        ctrl: true,
        alt: true,
        shift: true,
        ..Mods::NONE
    };
    rt.key(KeyEvent { key, mods });
    settle(rt, 1);
}

/// GIT-1, UI-1: the lines that differ from HEAD are marked; the keys of the keymap go to them; a commit in another
/// program takes the marks away.
#[test]
fn rs2_git1_ui1_the_marks_are_against_head_and_the_keys_go_to_them() {
    let project = repository();
    write(&project, FILE, &text());
    let mut rt = window(&project);
    open_file(&mut rt, FILE);
    wait_for_marks(&mut rt, &[(1..2, Kind::Modified), (5..6, Kind::Added)]);
    let mut at = |key: Key, line: usize| {
        press(&mut rt, key);
        wait_until(&mut rt, &format!("the caret is at {line}"), |s| {
            s.editor.front().is_some_and(|tab| tab.caret_line == line)
        });
    };
    at(Key::Down, 1);
    at(Key::Down, 5);
    at(Key::Down, 1);
    at(Key::Up, 5);
    git(project.root(), &["commit", "-q", "-a", "-m", "second"]);
    wait_for_marks(&mut rt, &[]);
}

/// GIT-1, GIT-3: Show Diff of the panel of a change opens the difference of the file at that change, and Jump to Source
/// comes back to its line in the document.
#[test]
fn rs2_git1_git3_show_diff_of_the_panel_opens_the_difference_at_the_change() {
    let project = repository();
    write(&project, FILE, &text());
    let mut rt = window(&project);
    open_file(&mut rt, FILE);
    wait_for_marks(&mut rt, &[(1..2, Kind::Modified), (5..6, Kind::Added)]);
    click(&mut rt, &bar_key(1));
    settle(&mut rt, 2);
    let panel = element(&rt, PANEL);
    assert_eq!(panel.label.as_deref(), Some("Added line 6"));
    click(&mut rt, SHOW_DIFF);
    wait_until(&mut rt, "the tab of the difference", |s| {
        s.editor.front_view().is_some()
    });
    crate::git_views::diff::wait_for_differences(&mut rt, 2);
    crate::git_views::kit::execute(&mut rt, "git.diff-jump-to-source", Vec::new());
    wait_until(&mut rt, "the line of the change", |s| {
        let front = s.editor.front();
        front.is_some_and(|tab| tab.name == FILE && tab.caret_line == 5)
    });
}
