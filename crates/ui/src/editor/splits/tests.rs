//! The tests of the splits in the window (E26, UI-3, docs/decisions/0177): on `rune::Runtime` without a screen. The first
//! ones carry over what `crates/app/tests/application/{splits,editor_splits,keyboard}.rs` of `gpui-final` checked.
//! `[a.txt* b.txt] | [b.txt*!]`: `*` is in front of its group, `!` is where the person works (`Editor::groups_shown`).

use std::fs;

use rune::{Key, Mods, Runtime};
use webcyclone_core::api::{
    commands::Argument,
    documents::{DocumentEdits, Documents as _},
    text::{Position, Range, TextEdit},
};

use super::{
    commands::{
        CHANGE_SPLITTER_ORIENTATION, MAXIMIZE, MOVE_TO_OPPOSITE_GROUP, NORMALIZE,
        OPEN_IN_OPPOSITE_GROUP, SPLIT_DOWN, SPLIT_RIGHT, STRETCH_BOTTOM, STRETCH_LEFT,
        STRETCH_RIGHT, STRETCH_TOP, UNSPLIT, UNSPLIT_ALL,
    },
    view::{edge_key, group_key},
};
use crate::{
    editor::{
        bar,
        plugin::{CLOSE_OTHER_TABS, CLOSE_TAB, OPEN_IN_RIGHT_SPLIT, PATH, UNDO},
        tabs::strip::Group,
        tests::{answer_of, documents, done, front_text, open, press, primary, run, typed, window},
        view::{scroll_key, text_key},
    },
    plugin::{
        MOVE_TO_NEXT_SPLIT, NEXT_SPLIT, PREVIOUS_SPLIT, SPLIT_AND_MOVE_DOWN, SPLIT_AND_MOVE_LEFT,
        SPLIT_AND_MOVE_RIGHT, SPLIT_AND_MOVE_UP,
    },
    testing::{TestProject, click, rect, settle, wait_until},
    window::State,
};

/// Without the saves by themselves, so that a tab that closes with changes asks.
fn project() -> TestProject {
    TestProject::new()
        .settings("[editor]\nautosave = false\n")
        .file("a.txt", "one\ntwo\nthree\n")
        .file("b.txt", "bee\n")
        .file("c.txt", "sea\n")
}

fn started(project: &TestProject, files: &[&str]) -> Runtime<State> {
    let mut rt = window(project);
    for file in files {
        open(&mut rt, file);
    }
    rt
}

fn shown(rt: &Runtime<State>) -> String {
    rt.state.editor.groups_shown()
}

/// Runs a command and lets the window do it.
fn does(rt: &mut Runtime<State>, command: &str) -> String {
    done(rt, command);
    shown(rt)
}

/// The tabs in front of the groups, in the order of the groups.
fn fronts(rt: &Runtime<State>) -> Vec<u64> {
    let groups = rt.state.editor.parts.splits.layout().groups();
    groups.iter().filter_map(|group| group.front()).collect()
}

fn text_of(rt: &Runtime<State>, tab: u64) -> String {
    rt.state.editor.tab(tab).expect("the tab").edit.text.clone()
}

fn caret_of(rt: &Runtime<State>, tab: u64) -> usize {
    rt.state.editor.tab(tab).expect("the tab").edit.focus
}

fn put_caret(rt: &mut Runtime<State>, at: usize) {
    crate::testing::select(rt, at..at);
}

/// A press in the text of a tab, at the start of its line `line`.
fn click_the_text(rt: &mut Runtime<State>, tab: u64, line: usize) {
    let [x, y, ..] = rect(rt, &text_key(tab));
    let height = rt.state.code_font.style().line_px();
    let (x, y) = (
        x + crate::editor::view::PAD_X + 1.,
        y + crate::editor::view::PAD_Y + (line as f32 + 0.5) * height,
    );
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(rt, 3);
}

#[test]
fn e26_ui3_a_split_shows_the_same_document_beside() {
    let project = project();
    let mut rt = started(&project, &["a.txt", "b.txt"]);
    assert_eq!(shown(&rt), "[a.txt b.txt*!]");
    assert_eq!(does(&mut rt, SPLIT_RIGHT), "[a.txt b.txt*] | [b.txt*!]");
    let [left, right] = fronts(&rt)[..] else {
        panic!("two groups");
    };
    // Side by side, each in a half of the room, with a bar of its own.
    let (one, other) = (rect(&rt, &text_key(left)), rect(&rt, &text_key(right)));
    assert_eq!(one[1], other[1]);
    assert!(other[0] > one[0] + 200., "{one:?} {other:?}");
    assert!(rt.find(&bar::tab_key(left)).is_some() && rt.find(&bar::tab_key(right)).is_some());
    assert!(rt.state.editor.front().unwrap().edit.focused);

    assert_eq!(
        does(&mut rt, SPLIT_DOWN),
        "[a.txt b.txt*] | ([b.txt*] / [b.txt*!])"
    );
    let fronts = fronts(&rt);
    let (above, below) = (
        rect(&rt, &text_key(fronts[1])),
        rect(&rt, &text_key(fronts[2])),
    );
    assert_eq!(above[0], below[0]);
    assert!(below[1] > above[1] + 100., "{above:?} {below:?}");
    assert_eq!(rt.state.editor.tabs.len(), 2, "one document for a file");
}

#[test]
fn e26_ui3_a_tab_moves_into_a_split_of_its_own() {
    let project = project();
    for (command, after) in [
        (SPLIT_AND_MOVE_RIGHT, "[a.txt*] | [b.txt*!]"),
        (SPLIT_AND_MOVE_LEFT, "[b.txt*!] | [a.txt*]"),
        (SPLIT_AND_MOVE_DOWN, "[a.txt*] / [b.txt*!]"),
        (SPLIT_AND_MOVE_UP, "[b.txt*!] / [a.txt*]"),
    ] {
        let mut rt = started(&project, &["a.txt", "b.txt"]);
        assert_eq!(does(&mut rt, command), after);
        // The only tab of a group stays where it is.
        assert_eq!(does(&mut rt, command), after);
        assert_eq!(front_text(&rt), "bee\n");
        typed(&mut rt, "x");
        assert_eq!(front_text(&rt), "xbee\n", "the focus went with it");
    }
}

/// ED-29: what is typed in one tab of a document is in the other at once, and the caret of the other stays on its text.
#[test]
fn e26_ed29_typing_in_one_split_is_seen_in_the_other() {
    let project = project();
    let mut rt = started(&project, &["a.txt"]);
    put_caret(&mut rt, 8);
    assert_eq!(does(&mut rt, SPLIT_RIGHT), "[a.txt*] | [a.txt*!]");
    let [left, right] = fronts(&rt)[..] else {
        panic!("two groups");
    };
    assert_eq!((caret_of(&rt, left), caret_of(&rt, right)), (8, 8));
    put_caret(&mut rt, 0);
    typed(&mut rt, "zero\n");
    assert_eq!(text_of(&rt, right), "zero\none\ntwo\nthree\n");
    assert_eq!(text_of(&rt, left), text_of(&rt, right));
    assert_eq!((caret_of(&rt, left), caret_of(&rt, right)), (13, 5));
    let tab = rt.state.editor.tab(left).unwrap();
    assert_eq!((tab.caret_line, tab.lines), (3, 5));
    // Both bars say that the file has changes.
    for tab in [left, right] {
        let said = crate::testing::element_text(&rt, &bar::tab_key(tab)).unwrap();
        assert!(said.contains("modified"), "{said}");
    }

    // The person goes over to the left one and types there; Undo takes back what was typed in either.
    click_the_text(&mut rt, left, 3);
    assert_eq!(shown(&rt), "[a.txt*!] | [a.txt*]");
    assert_eq!(rt.state.editor.front().unwrap().id, left);
    typed(&mut rt, "+");
    assert_eq!(text_of(&rt, right), "zero\none\ntwo\n+three\n");
    assert_eq!(text_of(&rt, left), text_of(&rt, right));
    press(&mut rt, Key::Text("z".into()), primary('z').mods);
    assert_eq!(text_of(&rt, right), "zero\none\ntwo\nthree\n");
    // Enter is a step of its own (E27).
    for undone in ["zeroone\ntwo\nthree\n", "one\ntwo\nthree\n"] {
        done(&mut rt, UNDO);
        assert_eq!(text_of(&rt, left), undone);
        assert_eq!(text_of(&rt, right), undone);
    }

    // One document for the plugins, with one version of the text.
    let document = documents(&rt).text("a.txt".into()).unwrap();
    assert_eq!(document.text, text_of(&rt, left));
}

/// A press in the text of another split puts the caret there, and the keys go to it: the first press is not lost.
#[test]
fn e26_a_press_goes_over_to_the_split() {
    let project = project();
    let mut rt = started(&project, &["a.txt", "b.txt"]);
    does(&mut rt, SPLIT_AND_MOVE_RIGHT);
    let [left, right] = fronts(&rt)[..] else {
        panic!("two groups");
    };
    click_the_text(&mut rt, left, 1);
    assert_eq!(shown(&rt), "[a.txt*!] | [b.txt*]");
    assert_eq!(caret_of(&rt, left), 4);
    typed(&mut rt, "+");
    assert_eq!(text_of(&rt, left), "one\n+two\nthree\n");
    assert_eq!(text_of(&rt, right), "bee\n");
    // The tab of the bar of a group is a way there too.
    click(&mut rt, &bar::tab_key(right));
    settle(&mut rt, 2);
    assert_eq!(shown(&rt), "[a.txt*] | [b.txt*!]");
    typed(&mut rt, "-");
    assert_eq!(text_of(&rt, right), "-bee\n");
}

#[test]
fn e26_ui1_the_keys_go_round_the_splits() {
    let project = project();
    let mut rt = started(&project, &["a.txt", "b.txt", "c.txt"]);
    does(&mut rt, SPLIT_AND_MOVE_RIGHT);
    does(&mut rt, SPLIT_RIGHT);
    assert_eq!(shown(&rt), "[a.txt b.txt*] | ([c.txt*] | [c.txt*!])");
    let alt = Mods {
        alt: true,
        ..Mods::NONE
    };
    press(&mut rt, Key::Tab, alt);
    assert_eq!(shown(&rt), "[a.txt b.txt*!] | ([c.txt*] | [c.txt*])");
    press(&mut rt, Key::Tab, Mods { shift: true, ..alt });
    assert_eq!(shown(&rt), "[a.txt b.txt*] | ([c.txt*] | [c.txt*!])");
    assert_eq!(front_text(&rt), "sea\n", "the field did not take the key");
    assert_eq!(
        does(&mut rt, PREVIOUS_SPLIT),
        "[a.txt b.txt*] | ([c.txt*!] | [c.txt*])"
    );
    assert_eq!(
        does(&mut rt, NEXT_SPLIT),
        "[a.txt b.txt*] | ([c.txt*] | [c.txt*!])"
    );
}

#[test]
fn e26_the_opposite_group_gets_the_tab() {
    let project = project();
    let mut rt = started(&project, &["a.txt", "b.txt", "c.txt"]);
    // Without a split there is no opposite group.
    assert_eq!(
        does(&mut rt, OPEN_IN_OPPOSITE_GROUP),
        "[a.txt b.txt c.txt*!]"
    );
    assert_eq!(
        does(&mut rt, MOVE_TO_OPPOSITE_GROUP),
        "[a.txt b.txt c.txt*!]"
    );
    does(&mut rt, SPLIT_AND_MOVE_RIGHT);
    does(&mut rt, PREVIOUS_SPLIT);
    assert_eq!(shown(&rt), "[a.txt b.txt*!] | [c.txt*]");
    assert_eq!(
        does(&mut rt, OPEN_IN_OPPOSITE_GROUP),
        "[a.txt b.txt*] | [c.txt b.txt*!]"
    );
    // The group that has the document shows it, without another tab.
    does(&mut rt, PREVIOUS_SPLIT);
    assert_eq!(
        does(&mut rt, OPEN_IN_OPPOSITE_GROUP),
        "[a.txt b.txt*] | [c.txt b.txt*!]"
    );
    // The tab that moves takes the place of the one that is there.
    assert_eq!(
        does(&mut rt, MOVE_TO_OPPOSITE_GROUP),
        "[a.txt b.txt*!] | [c.txt*]"
    );
    assert_eq!(
        does(&mut rt, MOVE_TO_NEXT_SPLIT),
        "[a.txt*] | [c.txt b.txt*!]"
    );
}

#[test]
fn e26_unsplit_joins_the_groups_and_leaves_one_tab_of_a_document() {
    let project = project();
    let mut rt = started(&project, &["a.txt", "b.txt"]);
    does(&mut rt, SPLIT_RIGHT);
    typed(&mut rt, "x");
    open(&mut rt, "c.txt");
    does(&mut rt, SPLIT_DOWN);
    assert_eq!(shown(&rt), "[a.txt b.txt*] | ([b.txt c.txt*] / [c.txt*!])");
    assert_eq!(does(&mut rt, UNSPLIT), "[a.txt b.txt*] | [c.txt*! b.txt]");
    assert_eq!(does(&mut rt, UNSPLIT_ALL), "[c.txt*! b.txt a.txt]");
    assert_eq!(rt.state.editor.tabs.len(), 3);
    // What was typed in the tab that closed is in the one that is left, with its Undo.
    open(&mut rt, "b.txt");
    assert_eq!(front_text(&rt), "xbee\n");
    press(&mut rt, Key::Text("z".into()), primary('z').mods);
    assert_eq!(front_text(&rt), "bee\n");
    // Nothing to join any more.
    assert_eq!(does(&mut rt, UNSPLIT), "[c.txt b.txt*! a.txt]");
}

#[test]
fn e26_the_orientation_of_a_split_changes() {
    let project = project();
    let mut rt = started(&project, &["a.txt"]);
    does(&mut rt, SPLIT_RIGHT);
    assert_eq!(
        does(&mut rt, CHANGE_SPLITTER_ORIENTATION),
        "[a.txt*] / [a.txt*!]"
    );
    let fronts = fronts(&rt);
    let (above, below) = (
        rect(&rt, &text_key(fronts[0])),
        rect(&rt, &text_key(fronts[1])),
    );
    assert!(above[0] == below[0] && above[1] < below[1]);
    assert_eq!(
        does(&mut rt, CHANGE_SPLITTER_ORIENTATION),
        "[a.txt*] | [a.txt*!]"
    );
}

/// ED-5: one of several tabs of a document closes without a question, the last one asks about the changes.
#[test]
fn e26_ed5_the_last_tab_of_a_document_asks_about_its_changes() {
    let project = project();
    let mut rt = started(&project, &["a.txt"]);
    does(&mut rt, SPLIT_RIGHT);
    typed(&mut rt, "x");
    assert_eq!(does(&mut rt, CLOSE_TAB), "[a.txt*!]");
    assert_eq!(rt.state.editor.closing, None);
    assert_eq!(front_text(&rt), "xone\ntwo\nthree\n");
    typed(&mut rt, "y");
    assert!(
        front_text(&rt).contains('y'),
        "the field that is left works"
    );
    let id = rt.state.editor.front;
    assert_eq!(does(&mut rt, CLOSE_TAB), "[a.txt*!]");
    assert_eq!(rt.state.editor.closing, id, "the question");
    crate::editor::answer_close(&mut rt.state.editor, Some(false));
    settle(&mut rt, 2);
    assert!(rt.state.editor.tabs.is_empty());
    assert_eq!(shown(&rt), "");
    assert!(documents(&rt).text("a.txt".into()).is_none());
}

/// The other tab closes: the document that was typed in stays, though the tab that has it is the one that closes.
#[test]
fn e26_any_of_the_tabs_of_a_document_closes() {
    let project = project();
    let mut rt = started(&project, &["b.txt", "a.txt"]);
    does(&mut rt, SPLIT_RIGHT);
    typed(&mut rt, "x");
    let [left, right] = fronts(&rt)[..] else {
        panic!("two groups");
    };
    crate::editor::ask_to_close(&mut rt.state.editor, left);
    settle(&mut rt, 2);
    assert_eq!(shown(&rt), "[b.txt*] | [a.txt*!]");
    assert_eq!(rt.state.editor.front, Some(right));
    assert_eq!(text_of(&rt, right), "xone\ntwo\nthree\n");
    // The one in front closes: the tab beside it comes to the front, the document stays in the other group.
    open(&mut rt, "b.txt");
    assert_eq!(shown(&rt), "[b.txt*] | [a.txt b.txt*!]");
    assert_eq!(does(&mut rt, CLOSE_TAB), "[b.txt*] | [a.txt*!]");
    assert_eq!(rt.state.editor.front, Some(right));
    // Close Other Tabs is about the group; a.txt has changes, so it comes to the front with the question.
    open(&mut rt, "c.txt");
    assert_eq!(
        does(&mut rt, CLOSE_OTHER_TABS),
        "[b.txt*] | [a.txt*! c.txt]"
    );
    assert_eq!(rt.state.editor.closing, Some(right));
}

/// The menu of a tab in a split where the person does not work is about the tabs of that split (E2, ED-03).
#[test]
fn e26_the_tabs_close_together_in_the_split_of_the_menu() {
    let project = project();
    let mut rt = started(&project, &["b.txt", "c.txt", "a.txt"]);
    assert_eq!(
        does(&mut rt, SPLIT_RIGHT),
        "[b.txt c.txt a.txt*] | [a.txt*!]"
    );
    let of = fronts(&rt)[0];
    crate::editor::closing::close_together(&mut rt.state.editor, Group::Others, Some(of));
    settle(&mut rt, 2);
    assert_eq!(shown(&rt), "[a.txt*] | [a.txt*!]");
    // The last ones of the split take it with them.
    crate::editor::closing::close_together(&mut rt.state.editor, Group::All, Some(of));
    settle(&mut rt, 2);
    assert_eq!(shown(&rt), "[a.txt*!]");
}

/// ED-5: a write that began in one tab ends in the document, though the person went over to the other tab meanwhile.
#[test]
fn e26_ed5_a_write_ends_in_the_other_tab() {
    let project = project();
    let mut rt = started(&project, &["a.txt"]);
    does(&mut rt, SPLIT_RIGHT);
    typed(&mut rt, "x");
    settle(&mut rt, 1);
    let [left, _] = fronts(&rt)[..] else {
        panic!("two groups");
    };
    let id = rt.state.editor.front.unwrap();
    crate::editor::save(&mut rt.state.editor, id, None);
    assert!(rt.state.editor.front().unwrap().saving);
    crate::editor::bring_to_front(&mut rt.state.editor, left);
    wait_until(&mut rt, "the write ends", |s| {
        s.editor.front().is_some_and(|tab| !tab.saving)
    });
    settle(&mut rt, 2);
    let editor = &rt.state.editor;
    for tab in fronts(&rt) {
        let tab = editor.tab(tab).unwrap();
        assert!(!tab.is_modified() && !tab.saving);
    }
    let file = project.root().join("a.txt");
    assert_eq!(fs::read_to_string(file).unwrap(), "xone\ntwo\nthree\n");
}

/// PL-7: the edits of a plugin come into every tab of the document, the one that is not in front too.
#[test]
fn e26_pl7_the_edits_of_a_plugin_are_in_every_tab() {
    let project = project();
    let mut rt = started(&project, &["a.txt"]);
    does(&mut rt, SPLIT_RIGHT);
    open(&mut rt, "b.txt");
    assert_eq!(shown(&rt), "[a.txt*] | [a.txt b.txt*!]");
    let tabs = rt.state.editor.order();
    let left = fronts(&rt)[0];
    let documents = documents(&rt);
    let version = documents.text("a.txt".into()).unwrap().version;
    let edit = |line, new: &str| {
        let at = Position::new(line, 0);
        TextEdit::new(Range::new(at, at), new)
    };
    let edits = DocumentEdits {
        path: "a.txt".into(),
        version: Some(version),
        edits: vec![edit(0, "// "), edit(2, "// ")],
    };
    answer_of(&mut rt, documents.apply(vec![edits])).unwrap();
    settle(&mut rt, 2);
    for tab in [left, tabs[0]] {
        assert_eq!(text_of(&rt, tab), "// one\ntwo\n// three\n");
    }
}

/// A file opens in the split where the person works, as in WebStorm, though another split has it.
#[test]
fn e26_nav7_a_file_opens_where_the_person_works() {
    let project = project();
    let mut rt = started(&project, &["a.txt", "b.txt"]);
    does(&mut rt, SPLIT_AND_MOVE_RIGHT);
    open(&mut rt, "a.txt");
    assert_eq!(shown(&rt), "[a.txt*] | [b.txt a.txt*!]");
    // And the tab that is there comes to the front.
    open(&mut rt, "b.txt");
    open(&mut rt, "a.txt");
    assert_eq!(shown(&rt), "[a.txt*] | [b.txt a.txt*!]");
    does(&mut rt, PREVIOUS_SPLIT);
    open(&mut rt, "c.txt");
    assert_eq!(shown(&rt), "[a.txt c.txt*!] | [b.txt a.txt*]");
}

#[test]
fn e26_a_file_opens_in_the_split_at_the_right() {
    let project = project();
    let mut rt = window(&project);
    let to_the_right = |rt: &mut Runtime<State>, path: &str| {
        let before = shown(rt);
        run(rt, OPEN_IN_RIGHT_SPLIT, vec![Argument::new(PATH, path)]);
        // The same document may be in front already, at the left.
        wait_until(rt, "the file is in front", |s| {
            let front = s.editor.front();
            front.is_some_and(|tab| tab.name == path) && s.editor.groups_shown() != before
        });
        settle(rt, 2);
        shown(rt)
    };
    // Nothing is open: there is nothing to be at the right of.
    assert_eq!(to_the_right(&mut rt, "a.txt"), "[a.txt*!]");
    assert_eq!(to_the_right(&mut rt, "b.txt"), "[a.txt*] | [b.txt*!]");
    does(&mut rt, PREVIOUS_SPLIT);
    // The split that is there takes the next one, and the one that has the file shows it.
    assert_eq!(to_the_right(&mut rt, "c.txt"), "[a.txt*] | [b.txt c.txt*!]");
    does(&mut rt, PREVIOUS_SPLIT);
    assert_eq!(to_the_right(&mut rt, "b.txt"), "[a.txt*] | [b.txt*! c.txt]");
    does(&mut rt, PREVIOUS_SPLIT);
    // The same document may be on both sides. A new tab comes beside the one in front (ED-12).
    assert_eq!(
        to_the_right(&mut rt, "a.txt"),
        "[a.txt*] | [b.txt a.txt*! c.txt]"
    );
}

/// The edge between two splits is dragged; each half has a tenth of the room at least.
#[test]
fn e26_the_edge_of_a_split_is_dragged() {
    let project = project();
    let mut rt = started(&project, &["a.txt"]);
    does(&mut rt, SPLIT_RIGHT);
    let groups = rt.state.editor.parts.splits.layout().groups();
    let keys: Vec<String> = groups.iter().map(|group| group_key(group.id)).collect();
    let super::layout::Node::Division(division) = rt.state.editor.parts.splits.layout().root()
    else {
        panic!("a split");
    };
    let edge = edge_key(division.id);
    let widths = |rt: &Runtime<State>| [rect(rt, &keys[0])[2], rect(rt, &keys[1])[2]];
    let [one, other] = widths(&rt);
    assert!((one - other).abs() < 2., "{one} {other}");
    let drag = |rt: &mut Runtime<State>, by: f32| {
        let (x, y) = rt.find(&edge).expect("the edge");
        rt.pointer_down(x, y);
        rt.pointer_move(x + by / 2., y);
        rt.frame(1. / 60.);
        rt.pointer_move(x + by, y);
        rt.frame(1. / 60.);
        rt.pointer_up(x + by, y);
        settle(rt, 3);
    };
    drag(&mut rt, 100.);
    let [after, _] = widths(&rt);
    assert!((after - one - 100.).abs() < 3., "{one} {after}");
    drag(&mut rt, 5000.);
    let [one, other] = widths(&rt);
    let share = other / (one + other);
    assert!((share - super::layout::LEAST).abs() < 0.01, "{share}");
}

/// The part of the room each group has along an axis (0 across, 1 down), in hundredths.
fn room(rt: &Runtime<State>, axis: usize) -> Vec<u32> {
    let groups = rt.state.editor.parts.splits.layout().groups();
    let sizes = groups
        .iter()
        .map(|group| rect(rt, &group_key(group.id))[2 + axis]);
    let sizes: Vec<f32> = sizes.collect();
    let all: f32 = sizes.iter().sum();
    let parts = sizes.iter().map(|size| (size / all * 100.).round() as u32);
    parts.collect()
}

/// E53, ED-21: the commands give the split in which the person works more of the room, all of it, and an even part again.
#[test]
fn e53_ed21_the_commands_change_the_room_of_a_split() {
    let project = project();
    let mut rt = started(&project, &["a.txt"]);
    does(&mut rt, SPLIT_RIGHT);
    let mut after = |command: &str, axis: usize| {
        does(&mut rt, command);
        settle(&mut rt, 3);
        room(&rt, axis)
    };
    assert_eq!(after(STRETCH_LEFT, 0), [45, 55]);
    assert_eq!(after(STRETCH_RIGHT, 0), [45, 55], "no edge there");
    assert_eq!(after(MAXIMIZE, 0), [10, 90]);
    assert_eq!(after(MAXIMIZE, 0), [50, 50], "a second time");
    assert_eq!(after(PREVIOUS_SPLIT, 0), [50, 50]);
    assert_eq!(after(STRETCH_RIGHT, 0), [55, 45]);
    assert_eq!(after(NORMALIZE, 0), [50, 50]);
    after(CHANGE_SPLITTER_ORIENTATION, 1);
    assert_eq!(after(STRETCH_BOTTOM, 1), [55, 45]);
    after(NEXT_SPLIT, 1);
    after(STRETCH_TOP, 1);
    assert_eq!(after(STRETCH_TOP, 1), [45, 55]);
}

/// E53, ED-22: with the setting a third split beside the others takes as much from both; without it a half of one.
#[test]
fn e53_ed22_the_setting_makes_nested_splits_even() {
    for (setting, expected) in [("", [50, 25, 25]), ("splits-even = true\n", [33, 33, 33])] {
        let settings = format!("[editor]\nautosave = false\n{setting}");
        let project = project().settings(&settings);
        let mut rt = started(&project, &["a.txt"]);
        does(&mut rt, SPLIT_RIGHT);
        does(&mut rt, SPLIT_RIGHT);
        settle(&mut rt, 3);
        assert_eq!(room(&rt, 0), expected, "{setting}");
    }
}

/// E53, ED-22: with the setting a file goes to its tab in another split, in front there rather than behind; one that the
/// split of the person has too stays there, and a new one opens there.
#[test]
fn e53_ed22_the_setting_goes_to_the_open_tab_of_another_split() {
    let settings = "[editor]\nautosave = false\nsplits-go-to-open-tab = true\n";
    let project = project().settings(settings);
    let mut rt = started(&project, &["a.txt", "b.txt"]);
    does(&mut rt, SPLIT_AND_MOVE_RIGHT);
    open(&mut rt, "a.txt");
    assert_eq!(shown(&rt), "[a.txt*!] | [b.txt*]", "it goes there");
    open(&mut rt, "c.txt");
    assert_eq!(shown(&rt), "[a.txt c.txt*!] | [b.txt*]", "a new one");
    does(&mut rt, OPEN_IN_OPPOSITE_GROUP);
    assert_eq!(shown(&rt), "[a.txt c.txt*] | [b.txt c.txt*!]");
    open(&mut rt, "c.txt");
    assert_eq!(shown(&rt), "[a.txt c.txt*] | [b.txt c.txt*!]", "it is here");
    // The first split has the file behind another one, the second one in front.
    open(&mut rt, "a.txt");
    does(&mut rt, NEXT_SPLIT);
    open(&mut rt, "b.txt");
    does(&mut rt, SPLIT_AND_MOVE_DOWN);
    assert_eq!(shown(&rt), "[a.txt* c.txt] | ([c.txt*] / [b.txt*!])");
    open(&mut rt, "c.txt");
    assert_eq!(shown(&rt), "[a.txt* c.txt] | ([c.txt*!] / [b.txt*])");
    // The file that is only looked at goes there too.
    let id = rt.state.editor.named("a.txt").unwrap().id;
    let (there, _) = super::tabs::preview(&mut rt.state.editor, id, false);
    assert_eq!(fronts(&rt)[0], there);
}

/// A text is where it was scrolled to when the tree of the splits changes around it: Rune forgets the scroll of an
/// element that is drawn at another place.
#[test]
fn e26_a_text_stays_where_it_was_scrolled_to() {
    let text: String = (0..400).map(|line| format!("line {line}\n")).collect();
    let project = project().file("long.txt", &text);
    let mut rt = started(&project, &["long.txt"]);
    let line = rt.state.code_font.style().line_px();
    let first = |rt: &Runtime<State>, tab: u64| {
        let body = rect(rt, &scroll_key(tab));
        let text = rect(rt, &text_key(tab));
        ((body[1] - text[1]) / line).round()
    };
    let tab = rt.state.editor.front.unwrap();
    rt.update(|_, tx| tx.scroll_to_instant(scroll_key(tab), 0., 100. * line));
    settle(&mut rt, 3);
    assert_eq!(first(&rt, tab), 100.);
    does(&mut rt, SPLIT_RIGHT);
    let [left, right] = fronts(&rt)[..] else {
        panic!("two groups");
    };
    assert_eq!((first(&rt, left), first(&rt, right)), (100., 100.));
    // Each is scrolled by itself.
    rt.update(|_, tx| tx.scroll_to_instant(scroll_key(right), 0., 200. * line));
    settle(&mut rt, 3);
    assert_eq!((first(&rt, left), first(&rt, right)), (100., 200.));
    does(&mut rt, SPLIT_DOWN);
    assert_eq!((first(&rt, left), first(&rt, right)), (100., 200.));
    does(&mut rt, UNSPLIT_ALL);
    let front = rt.state.editor.front.unwrap();
    assert_eq!(first(&rt, front), 200.);
}

/// RS-13: a file that goes to the Trash or moves does it in every tab.
#[test]
fn e26_rs13_every_tab_follows_its_file() {
    let project = project();
    let mut rt = started(&project, &["b.txt", "a.txt"]);
    does(&mut rt, SPLIT_RIGHT);
    crate::editor::files::tabs::follow_the_move(&mut rt.state.editor, "a.txt", "d.txt");
    settle(&mut rt, 2);
    assert_eq!(shown(&rt), "[b.txt d.txt*] | [d.txt*!]");
    crate::editor::files::tabs::close_the_deleted(&mut rt.state.editor, "d.txt");
    settle(&mut rt, 2);
    assert_eq!(shown(&rt), "[b.txt*!]");
}
