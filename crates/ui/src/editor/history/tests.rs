//! The history of the editors in the window (RS-1, NAV-7, UI-3): the tests of `main`
//! (`crates/app/tests/application/navigation.rs`, `keyboard.rs`) on `rune::Runtime`, with real files and the keys of the
//! default keymap. The names keep the requirement of `main` and add `rs1_`.

use rune::{Mods, PhysicalInput, Runtime};
use webcyclone_core::api::{
    documents::{DocumentEdits, Documents as _},
    positions,
    text::{Position, Range, TextEdit},
};

use super::places::JUMP_LINES;
use crate::{
    editor::{self, go_to_line, view},
    palettes::{self, Kind},
    testing::{
        TestProject, click, element_text, headless, open_file, press_keys, rect, settle, type_text,
        wait_until,
    },
    window::State,
};

const MAIN: &str = "src/main.ts";
const OTHER: &str = "src/other.ts";
const THIRD: &str = "src/third.ts";

/// A project with three files of 60 lines; line `n` of each says `line n of <name>`.
fn window() -> (TestProject, Runtime<State>) {
    let mut project = TestProject::new();
    for path in [MAIN, OTHER, THIRD] {
        let name = path.rsplit('/').next().unwrap();
        let lines: String = (0..60)
            .map(|line| format!("line {line} of {name}\n"))
            .collect();
        project = project.file(path, &lines);
    }
    let rt = start(&project);
    (project, rt)
}

fn start(project: &TestProject) -> Runtime<State> {
    let mut rt = headless(State::opening(project.startup(), None), false);
    wait_until(&mut rt, "the keymap of the person is read", |s| {
        let project = s.project.as_ref();
        project.is_some_and(|project| project.configuration_read.is_closed())
    });
    rt
}

/// Where the person is, as the core knows it.
fn caret(rt: &Runtime<State>) -> (String, u32, u32) {
    let store = rt.state.project.as_ref().unwrap().documents.store();
    let active = store.active().expect("a document is open");
    (active.path, active.caret.line, active.caret.character)
}

fn at(path: &str, line: u32, character: u32) -> (String, u32, u32) {
    (path.to_owned(), line, character)
}

/// Puts the caret of the document in front at a place, as a click does.
fn click_at(rt: &mut Runtime<State>, line: u32, character: u32) {
    rt.update(move |s, _| {
        let id = s.editor.front.unwrap();
        let tab = s.editor.tab_mut(id).unwrap();
        let at = positions::offset(&tab.edit.text, Position::new(line, character));
        tab.edit.set_caret(at);
        s.editor.touched();
    });
    settle(rt, 2);
}

/// `editor.open-file` with a place, as a result of a search opens it.
fn open_place(rt: &mut Runtime<State>, path: &str, line: u32, character: u32) {
    let runner = rt.state.project.as_ref().unwrap().runner.clone();
    let place = Position::new(line, character);
    palettes::open::open_file(&runner, path, Some(place)).unwrap();
    let wanted = at(path, line, character);
    wait_until(rt, "the place is open", |s| {
        let store = s.project.as_ref().unwrap().documents.store();
        store.active().is_some_and(|active| {
            (active.path, active.caret.line, active.caret.character) == wanted
        })
    });
    settle(rt, 2);
}

fn close(rt: &mut Runtime<State>, path: &str) {
    let id = rt.state.editor.named(path).expect("an open document").id;
    rt.update(move |s, _| editor::close(&mut s.editor, id));
    settle(rt, 2);
}

fn front(rt: &Runtime<State>) -> &str {
    &rt.state.editor.front().unwrap().name
}

fn back(rt: &mut Runtime<State>) {
    press_keys(rt, "cmd-[");
    settle(rt, 2);
}

fn forward(rt: &mut Runtime<State>) {
    press_keys(rt, "cmd-]");
    settle(rt, 2);
}

fn wait_for_front(rt: &mut Runtime<State>, path: &str) {
    wait_until(rt, "the document is in front", |s| {
        s.editor.front().is_some_and(|tab| tab.name == path)
    });
    settle(rt, 2);
}

/// The paths of the rows of the palette that is open and the highlighted one.
fn files(rt: &Runtime<State>) -> (Vec<String>, Option<String>) {
    let palette = rt.state.palettes.open.as_ref().expect("a palette is open");
    let paths = palette.rows.iter().map(|row| match &row.target {
        palettes::Target::Recent(file) => file.path.clone(),
        other => panic!("{other:?}"),
    });
    let paths: Vec<String> = paths.collect();
    let selected = palette.selected.map(|index| paths[index].clone());
    (paths, selected)
}

fn note(rt: &Runtime<State>) -> Option<String> {
    rt.state.palettes.open.as_ref()?.note.clone()
}

/// The cards of the commands that failed.
fn messages(rt: &Runtime<State>) -> Vec<String> {
    let cards = &rt.state.shell.cards.commands;
    cards.iter().map(|card| card.text.clone()).collect()
}

/// NAV-7 (`main`: `nav7_recent_files_start_with_the_file_before_the_current_one_and_enter_goes_back`): the current file
/// is where the person is, not in the list; Enter goes to the one before it, twice is there and back.
#[test]
fn rs1_nav7_recent_files_start_with_the_file_before_the_current_one_and_enter_goes_back() {
    let (_project, mut rt) = window();
    press_keys(&mut rt, "cmd-e");
    assert_eq!(note(&rt).as_deref(), Some("No other file was open yet"));
    press_keys(&mut rt, "escape");
    for path in [MAIN, OTHER, THIRD, OTHER] {
        open_file(&mut rt, path);
    }
    press_keys(&mut rt, "cmd-e");
    assert_eq!(
        files(&rt),
        (vec![THIRD.into(), MAIN.into()], Some(THIRD.into()))
    );
    press_keys(&mut rt, "enter");
    assert!(rt.state.palettes.open.is_none());
    wait_for_front(&mut rt, THIRD);
    type_text(&mut rt, "x");
    assert!(
        rt.state.editor.front().unwrap().edit.text.starts_with('x'),
        "the editor has the focus"
    );
    press_keys(&mut rt, "cmd-e");
    press_keys(&mut rt, "enter");
    wait_for_front(&mut rt, OTHER);
}

/// NAV-7 (`main`: `nav7_typing_filters_recent_files_in_their_order`).
#[test]
fn rs1_nav7_typing_filters_recent_files_in_their_order() {
    let (_project, mut rt) = window();
    for path in [THIRD, MAIN, OTHER] {
        open_file(&mut rt, path);
    }
    press_keys(&mut rt, "cmd-e");
    settle(&mut rt, 2);
    type_text(&mut rt, "i");
    assert_eq!(
        files(&rt),
        (vec![MAIN.into(), THIRD.into()], Some(MAIN.into())),
        "both have an `i`, the last one first"
    );
    type_text(&mut rt, "rd");
    assert_eq!(files(&rt), (vec![THIRD.into()], Some(THIRD.into())));
    type_text(&mut rt, "zz");
    assert_eq!(files(&rt), (vec![], None));
    assert_eq!(note(&rt).as_deref(), Some("No recent file matches"));
}

/// NAV-7 (`main`: `nav7_a_closed_file_is_in_recent_files_and_opens_again_where_the_caret_was`).
#[test]
fn rs1_nav7_a_closed_file_opens_again_where_the_caret_was() {
    let (_project, mut rt) = window();
    open_file(&mut rt, OTHER);
    click_at(&mut rt, 7, 3);
    open_file(&mut rt, MAIN);
    close(&mut rt, OTHER);
    press_keys(&mut rt, "cmd-e");
    assert_eq!(files(&rt).0, [OTHER]);
    press_keys(&mut rt, "enter");
    wait_for_front(&mut rt, OTHER);
    assert_eq!(caret(&rt), at(OTHER, 7, 3));
    assert!(messages(&rt).is_empty(), "{:?}", messages(&rt));
}

/// NAV-7 (`main`: `nav7_a_closed_file_gone_from_the_disk_leaves_recent_files`,
/// `nav7_an_open_document_whose_file_is_gone_is_marked_in_recent_files`): a closed file that is gone leaves the list
/// while the palette is open and does not come back; an open document whose file is gone stays, struck through as its
/// tab is, because its text is still there.
#[test]
fn rs1_nav7_a_closed_file_gone_from_the_disk_leaves_and_an_open_one_is_marked() {
    let (project, mut rt) = window();
    for path in [THIRD, OTHER, MAIN] {
        open_file(&mut rt, path);
    }
    close(&mut rt, OTHER);
    std::fs::remove_file(project.root().join(OTHER)).unwrap();
    std::fs::remove_file(project.root().join(THIRD)).unwrap();
    wait_until(&mut rt, "the tab of the gone file says so", |s| {
        s.editor.named(THIRD).is_some_and(|tab| tab.is_deleted())
    });
    press_keys(&mut rt, "cmd-e");
    wait_until(&mut rt, "the closed file left the list", |s| {
        palettes::labels(s) == ["third.ts"]
    });
    assert_eq!(files(&rt).1.as_deref(), Some(THIRD));
    let row = &rt.state.palettes.open.as_ref().unwrap().rows[0];
    assert!(row.decor.struck, "marked as its tab is");
    press_keys(&mut rt, "escape");
    press_keys(&mut rt, "cmd-e");
    assert_eq!(files(&rt).0, [THIRD], "and the list forgot it");
}

/// NAV-7 (`main`: `nav7_a_place_opened_with_open_file_is_a_jump_however_short`): a place opened by a search, by a
/// result in a window, by File Structure.
#[test]
fn rs1_nav7_a_place_opened_with_open_file_is_a_jump_however_short() {
    let (_project, mut rt) = window();
    open_file(&mut rt, MAIN);
    click_at(&mut rt, 2, 4);
    open_place(&mut rt, MAIN, 5, 1);
    back(&mut rt);
    assert_eq!(caret(&rt), at(MAIN, 2, 4), "three lines away is a jump too");
    forward(&mut rt);
    assert_eq!(caret(&rt), at(MAIN, 5, 1));
    open_place(&mut rt, OTHER, 30, 0);
    back(&mut rt);
    assert_eq!(caret(&rt), at(MAIN, 5, 1));
    back(&mut rt);
    assert_eq!(
        caret(&rt),
        at(MAIN, 5, 1),
        "2:4 is the place of 5:1, which came after it"
    );
    forward(&mut rt);
    assert_eq!(caret(&rt), at(OTHER, 30, 0));
    // A click a line away is no jump.
    click_at(&mut rt, 31, 0);
    back(&mut rt);
    assert_eq!(caret(&rt), at(MAIN, 5, 1));
    assert!(messages(&rt).is_empty());
}

/// NAV-7 (`main`: `nav7_another_tab_is_a_jump`): the tab is chosen with a click on it.
#[test]
fn rs1_nav7_another_tab_is_a_jump() {
    let (_project, mut rt) = window();
    open_file(&mut rt, MAIN);
    click_at(&mut rt, 9, 2);
    open_file(&mut rt, OTHER);
    click_at(&mut rt, 1, 1);
    let tab = view::tab_key(rt.state.editor.named(MAIN).unwrap().id);
    click(&mut rt, &tab);
    settle(&mut rt, 2);
    assert_eq!(caret(&rt), at(MAIN, 9, 2));
    back(&mut rt);
    assert_eq!(caret(&rt), at(OTHER, 1, 1));
    back(&mut rt);
    assert_eq!(caret(&rt), at(MAIN, 9, 2));
}

/// NAV-7 (`main`: `nav7_a_far_move_of_the_caret_is_a_jump_and_arrows_and_typing_are_not`).
#[test]
fn rs1_nav7_a_far_move_of_the_caret_is_a_jump_and_arrows_and_typing_are_not() {
    let (_project, mut rt) = window();
    open_file(&mut rt, MAIN);
    for _ in 0..JUMP_LINES + 4 {
        press_keys(&mut rt, "down");
    }
    settle(&mut rt, 1);
    assert_eq!(
        caret(&rt),
        at(MAIN, JUMP_LINES + 4, 0),
        "one line at a time"
    );
    for _ in 0..JUMP_LINES + 2 {
        press_keys(&mut rt, "enter");
    }
    press_keys(&mut rt, "cmd-home");
    settle(&mut rt, 2);
    assert_eq!(caret(&rt), at(MAIN, 0, 0));
    let from = at(MAIN, 2 * JUMP_LINES + 6, 0);
    back(&mut rt);
    assert_eq!(caret(&rt), from, "neither the arrows nor typing were jumps");
    back(&mut rt);
    assert_eq!(caret(&rt), from, "nothing before");
    forward(&mut rt);
    assert_eq!(caret(&rt), at(MAIN, 0, 0));
}

/// NAV-7 (`main`: `nav7_places_next_to_each_other_are_one_place`).
#[test]
fn rs1_nav7_places_next_to_each_other_are_one_place() {
    let (_project, mut rt) = window();
    open_file(&mut rt, OTHER);
    for line in [20, 22, 24] {
        open_place(&mut rt, MAIN, line, 0);
    }
    open_place(&mut rt, THIRD, 0, 0);
    back(&mut rt);
    assert_eq!(caret(&rt), at(MAIN, 24, 0));
    back(&mut rt);
    assert_eq!(caret(&rt), at(OTHER, 0, 0), "20 and 22 are the place of 24");
}

/// NAV-7 (`main`: `nav7_a_jump_after_back_cuts_the_way_forward`).
#[test]
fn rs1_nav7_a_jump_after_back_cuts_the_way_forward() {
    let (_project, mut rt) = window();
    for path in [MAIN, OTHER, THIRD] {
        open_file(&mut rt, path);
    }
    back(&mut rt);
    back(&mut rt);
    assert_eq!(front(&rt), MAIN);
    forward(&mut rt);
    assert_eq!(front(&rt), OTHER);
    open_place(&mut rt, MAIN, 40, 0);
    forward(&mut rt);
    assert_eq!(caret(&rt), at(MAIN, 40, 0), "the way forward is gone");
    back(&mut rt);
    assert_eq!(front(&rt), OTHER);
}

/// NAV-7 (`main`: `nav7_back_opens_a_closed_file_again`, `nav7_typing_while_a_closed_file_opens_is_not_a_jump`): what
/// the person does while a closed file is read for Back is no jump, so the way forward stays.
#[test]
fn rs1_nav7_back_opens_a_closed_file_again_and_typing_meanwhile_is_not_a_jump() {
    let (_project, mut rt) = window();
    open_file(&mut rt, OTHER);
    click_at(&mut rt, 12, 5);
    open_file(&mut rt, MAIN);
    close(&mut rt, OTHER);
    press_keys(&mut rt, "cmd-[");
    // Before the file is read: the editor in front may still be the one of main.ts.
    click_at(&mut rt, 45, 0);
    wait_for_front(&mut rt, OTHER);
    // The caret of the closed file, unless the click came after it.
    wait_until(&mut rt, "the place", |s| {
        s.editor.history.borrow().opening.is_none()
    });
    forward(&mut rt);
    assert_eq!(front(&rt), MAIN, "the way forward is there");
    assert!(messages(&rt).is_empty());
    back(&mut rt);
    assert_eq!(caret(&rt), at(OTHER, 12, 5));
}

/// NAV-7 (`main`: `nav7_edits_above_a_place_move_it`): the text above a place changes while the person is elsewhere, as a
/// plugin changes it: Back lands on the same text.
#[test]
fn rs1_nav7_edits_above_a_place_move_it() {
    let (_project, mut rt) = window();
    open_file(&mut rt, MAIN);
    click_at(&mut rt, 30, 2);
    open_file(&mut rt, OTHER);
    // Three lines in, one out, above line 30 of the other document.
    let inserted = TextEdit::new(Range::at(Position::new(1, 0)), "a\nb\nc\n");
    let deleted = TextEdit::new(Range::new(Position::new(10, 0), Position::new(11, 0)), "");
    let edits = DocumentEdits {
        path: MAIN.into(),
        version: Some(rt.state.editor.named(MAIN).unwrap().version),
        edits: vec![inserted, deleted],
    };
    let project = rt.state.project.clone().unwrap();
    let (sent, applied) = async_channel::bounded(1);
    let documents = project.documents.clone();
    project.runtime.spawn(Box::pin(async move {
        let _ = sent.send(documents.apply(vec![edits]).await).await;
    }));
    wait_until(&mut rt, "the edits are in the text", |s| {
        let tab = s.editor.named(MAIN).unwrap();
        tab.edit.text.starts_with("line 0 of main.ts\na\nb\nc\n")
    });
    applied.recv_blocking().unwrap().unwrap();
    back(&mut rt);
    assert_eq!(caret(&rt), at(MAIN, 32, 2));
    let text = &rt.state.editor.front().unwrap().edit.text;
    assert_eq!(text.lines().nth(32), Some("line 30 of main.ts"));
}

/// NAV-7, ED-7 (`main`: `nav7_places_are_counted_in_utf16_with_cyrillic_and_emoji`): a place after Cyrillic letters and
/// emoji, and what is typed before it on its line.
#[test]
fn rs1_nav7_places_are_counted_in_utf16_with_cyrillic_and_emoji() {
    let line = "const привет = \"👋 мир\"; // цель";
    let text: String = (0..40).map(|_| format!("{line}\n")).collect();
    let project = TestProject::new().file(MAIN, &text);
    let mut rt = start(&project);
    open_file(&mut rt, MAIN);
    // Before `цель`: the emoji is two units.
    let before = positions::utf16_len(&line[..line.find("цель").unwrap()]);
    assert_eq!(before, 28);
    click_at(&mut rt, 1, before);
    press_keys(&mut rt, "cmd-down");
    settle(&mut rt, 2);
    click_at(&mut rt, 1, 0);
    type_text(&mut rt, "🎉ё");
    settle(&mut rt, 2);
    back(&mut rt);
    assert_eq!(
        caret(&rt),
        at(MAIN, 40, 0),
        "where the caret jumped from to type"
    );
    back(&mut rt);
    assert_eq!(
        caret(&rt),
        at(MAIN, 1, before + 3),
        "🎉 is two units, ё one"
    );
    let tab = rt.state.editor.front().unwrap();
    let rest = tab.edit.text[tab.edit.focus..].lines().next();
    assert_eq!(rest, Some("цель"));
}

/// NAV-7 (`main`: `nav7_a_place_past_the_end_is_the_end`): the file got shorter while it was closed.
#[test]
fn rs1_nav7_a_place_past_the_end_is_the_end() {
    let (project, mut rt) = window();
    open_file(&mut rt, OTHER);
    click_at(&mut rt, 50, 3);
    open_file(&mut rt, MAIN);
    close(&mut rt, OTHER);
    std::fs::write(project.root().join(OTHER), "short\nfile").unwrap();
    back(&mut rt);
    wait_for_front(&mut rt, OTHER);
    assert_eq!(caret(&rt), at(OTHER, 1, 4));
}

/// NAV-7 (`main`: `nav7_back_to_a_file_that_is_gone_forgets_it_and_says_so`): the person is told once, the history stays
/// as it was and forgets the file.
#[test]
fn rs1_nav7_back_to_a_file_that_is_gone_forgets_it_and_says_so() {
    let (project, mut rt) = window();
    for path in [THIRD, OTHER, MAIN] {
        open_file(&mut rt, path);
    }
    close(&mut rt, OTHER);
    std::fs::remove_file(project.root().join(OTHER)).unwrap();
    back(&mut rt);
    wait_until(&mut rt, "the person is told", |s| {
        !s.shell.cards.commands.is_empty()
    });
    assert_eq!(front(&rt), MAIN, "the person stays where they were");
    let told = messages(&rt);
    assert_eq!(told.len(), 1, "{told:?}");
    assert!(told[0].contains(OTHER), "{told:?}");
    back(&mut rt);
    assert_eq!(front(&rt), THIRD, "the place before it");
    assert_eq!(messages(&rt).len(), 1, "no second try of the gone file");
    forward(&mut rt);
    assert_eq!(front(&rt), MAIN);
}

/// NAV-7 (`main`: `nav7_undo_that_moves_the_caret_far_is_not_a_jump`): undo takes the caret back to what it undoes,
/// however far: an edit, not a jump.
#[test]
fn rs1_nav7_undo_that_moves_the_caret_far_is_not_a_jump() {
    let (_project, mut rt) = window();
    open_file(&mut rt, MAIN);
    click_at(&mut rt, 2, 0);
    type_text(&mut rt, "abc");
    settle(&mut rt, 1);
    press_keys(&mut rt, "cmd-down");
    settle(&mut rt, 2);
    click_at(&mut rt, 40, 0);
    press_keys(&mut rt, "cmd-z");
    settle(&mut rt, 2);
    assert_eq!(caret(&rt).1, 2, "undo moved the caret far");
    back(&mut rt);
    assert_eq!(
        caret(&rt),
        at(MAIN, 60, 0),
        "where the caret jumped from to line 40, not line 40 itself"
    );
}

/// NAV-7 (`main`: `nav7_go_to_line_is_a_jump_and_a_far_match_of_find_is_one`, without Find, which is another station's):
/// the bar opens with the place of the caret selected, takes a line and a column, says nothing of what is no place, and
/// closes with the focus back in the text.
#[test]
fn rs1_nav7_go_to_line_is_a_jump() {
    let (_project, mut rt) = window();
    open_file(&mut rt, MAIN);
    click_at(&mut rt, 2, 3);
    press_keys(&mut rt, "cmd-l");
    settle(&mut rt, 2);
    let bar = element_text(&rt, go_to_line::BAR).expect("the bar is open");
    assert!(bar.contains("Line:Column"), "{bar}");
    assert!(bar.contains("3:4"), "{bar}");
    type_text(&mut rt, "x");
    press_keys(&mut rt, "enter");
    assert!(rt.find(go_to_line::BAR).is_some(), "no place: it stays");
    press_keys(&mut rt, "backspace");
    type_text(&mut rt, "5:3");
    press_keys(&mut rt, "enter");
    settle(&mut rt, 2);
    assert!(rt.state.editor.go_to_line.is_none());
    assert_eq!(caret(&rt), at(MAIN, 4, 2));
    type_text(&mut rt, "y");
    settle(&mut rt, 1);
    assert_eq!(caret(&rt), at(MAIN, 4, 3), "the text has the focus");
    back(&mut rt);
    assert_eq!(caret(&rt), at(MAIN, 2, 3), "two lines away");
    // Escape closes it and moves nothing.
    press_keys(&mut rt, "cmd-l");
    type_text(&mut rt, "30");
    press_keys(&mut rt, "escape");
    settle(&mut rt, 2);
    assert!(rt.state.editor.go_to_line.is_none());
    assert_eq!(caret(&rt), at(MAIN, 2, 3));
}

/// RS-1: the line a jump lands on is lit at once and goes out by itself; a click lights nothing.
#[test]
fn rs1_the_line_of_a_jump_flashes_and_goes_out() {
    let (_project, mut rt) = window();
    open_file(&mut rt, MAIN);
    click_at(&mut rt, 8, 0);
    assert!(
        rt.state.editor.flash.is_none(),
        "neither the file nor a click"
    );
    open_place(&mut rt, MAIN, 20, 0);
    let id = rt.state.editor.front.unwrap();
    let flash = rt.state.editor.flash.expect("the line is lit");
    assert_eq!((flash.tab, flash.line), (id, 20));
    let key = format!("editor-flash-{id}");
    let caret_line = format!("editor-caret-line-{id}");
    assert_eq!(
        rect(&rt, &key),
        rect(&rt, &caret_line),
        "over the line of the caret"
    );
    settle(&mut rt, 30);
    assert!(rt.state.editor.flash.is_none(), "it went out");
    settle(&mut rt, 60);
    assert!(rt.find(&key).is_none());
    back(&mut rt);
    let flash = rt.state.editor.flash.expect("Back lights its line too");
    assert_eq!(flash.line, 8);
    settle(&mut rt, 90);
    press_keys(&mut rt, "cmd-l");
    type_text(&mut rt, "13");
    press_keys(&mut rt, "enter");
    let flash = rt.state.editor.flash.expect("and so does Go to Line");
    assert_eq!(flash.line, 12);
}

/// Where the caret is in the part of the text that the window shows: from the end of the numbers of the lines and from
/// the top, then the size of that part.
fn in_sight(rt: &Runtime<State>) -> ([f32; 2], [f32; 2]) {
    let tab = rt.state.editor.front().unwrap();
    let style = rt.state.code_font.style();
    let viewport = rect(rt, &view::scroll_key(tab.id));
    let numbers = rect(rt, &format!("editor-gutter-{}", tab.id));
    let field = rect(rt, &view::text_key(tab.id));
    let before = &tab.edit.text[..tab.edit.focus];
    let column = before.rsplit('\n').next().unwrap();
    let x = field[0] + view::PAD_X + rune::text::advance(column, style);
    let y = field[1] + view::PAD_Y + tab.caret_line as f32 * style.line_px();
    let left = numbers[0] + numbers[2];
    (
        [x - left, y - viewport[1]],
        [viewport[0] + viewport[2] - left, viewport[3]],
    )
}

/// RS-1, NAV-7: the place a command goes to is where the person sees it — in the middle when it was out of sight, while
/// a line already in sight does not move the text; a far column comes from behind the right edge, and the first one from
/// behind the numbers of the lines.
#[test]
fn rs1_nav7_the_place_of_a_jump_comes_into_sight() {
    let long = "a".repeat(400);
    let lines: String = (0..300)
        .map(|line| match line {
            200 => format!("{long}\n"),
            _ => format!("line {line}\n"),
        })
        .collect();
    let project = TestProject::new()
        .file(MAIN, &lines)
        .file(OTHER, "one\ntwo\n");
    let mut rt = start(&project);
    open_file(&mut rt, MAIN);
    let line = rt.state.code_font.style().line_px();
    let go = |rt: &mut Runtime<State>, place: &str| {
        press_keys(rt, "cmd-l");
        settle(rt, 2);
        type_text(rt, place);
        press_keys(rt, "enter");
        settle(rt, 3);
    };
    let is_in_the_middle = |rt: &Runtime<State>| {
        let ([_, y], [_, height]) = in_sight(rt);
        (y + line / 2. - height / 2.).abs() <= line
    };

    go(&mut rt, "150:3");
    assert_eq!(caret(&rt), at(MAIN, 149, 2));
    assert!(is_in_the_middle(&rt), "{:?}", in_sight(&rt));

    let ([_, before], _) = in_sight(&rt);
    go(&mut rt, "153:1");
    let ([_, after], _) = in_sight(&rt);
    assert!(
        (after - before - 3. * line).abs() < 0.5,
        "the text stays: the caret went from {before} to {after}"
    );

    go(&mut rt, "201:390");
    let ([x, _], [width, _]) = in_sight(&rt);
    assert!((0. ..width).contains(&x), "{x} of {width}");
    assert!(is_in_the_middle(&rt), "{:?}", in_sight(&rt));
    go(&mut rt, "201:1");
    let ([x, _], _) = in_sight(&rt);
    assert_eq!(x, view::PAD_X, "clear of the numbers of the lines");

    // The place of a file that opens, and the one Back opens again.
    let id = rt.state.editor.front.unwrap();
    open_file(&mut rt, OTHER);
    rt.update(move |s, _| editor::close(&mut s.editor, id));
    settle(&mut rt, 2);
    open_place(&mut rt, MAIN, 249, 0);
    settle(&mut rt, 2);
    assert!(is_in_the_middle(&rt), "{:?}", in_sight(&rt));
    back(&mut rt);
    wait_for_front(&mut rt, OTHER);
    back(&mut rt);
    wait_for_front(&mut rt, MAIN);
    assert_eq!(caret(&rt), at(MAIN, 200, 0));
    let ([_, y], [_, height]) = in_sight(&rt);
    assert!((0. ..height - line).contains(&y), "{y} of {height}");
}

/// RS-1: another tab in front and back again shows the part of the text that was there, with no jump of its own.
#[test]
fn rs1_a_tab_keeps_its_scroll_while_another_one_is_in_front() {
    let lines: String = (0..300).map(|line| format!("line {line}\n")).collect();
    let project = TestProject::new()
        .file(MAIN, &lines)
        .file(OTHER, "one\ntwo\n");
    let mut rt = start(&project);
    open_place(&mut rt, MAIN, 149, 0);
    let id = rt.state.editor.front.unwrap();
    let place = in_sight(&rt);
    open_file(&mut rt, OTHER);
    settle(&mut rt, 30);
    click(&mut rt, &view::tab_key(id));
    settle(&mut rt, 3);
    assert_eq!(front(&rt), MAIN);
    assert_eq!(in_sight(&rt), place);
}

/// The Switcher with the modifier keys held as `mods`.
fn hold(rt: &mut Runtime<State>, mods: Mods) {
    rt.physical_input(PhysicalInput::Modifiers(mods));
    rt.frame(1. / 60.);
}

const CTRL: Mods = Mods {
    ctrl: true,
    ..Mods::NONE
};

const CTRL_SHIFT: Mods = Mods {
    ctrl: true,
    shift: true,
    ..Mods::NONE
};

/// UI-3 (`main`: `ui3_the_switcher_goes_to_the_file_before_when_ctrl_is_let_go`): Ctrl+Tab lists the open files, the
/// current one first, and highlights the one before it; Tab with Ctrl held goes down the list, letting Ctrl go opens the
/// highlighted file. Opened without Ctrl, it waits for Enter.
#[test]
fn rs1_ui3_the_switcher_goes_to_the_file_before_when_ctrl_is_let_go() {
    let (_project, mut rt) = window();
    open_file(&mut rt, "src/main.ts");
    for path in [THIRD, OTHER, MAIN] {
        open_file(&mut rt, path);
    }
    hold(&mut rt, CTRL);
    press_keys(&mut rt, "ctrl-tab");
    assert_eq!(
        rt.state.palettes.open.as_ref().unwrap().kind,
        Kind::Switcher
    );
    assert_eq!(
        files(&rt),
        (
            vec![MAIN.into(), OTHER.into(), THIRD.into()],
            Some(OTHER.into())
        )
    );
    press_keys(&mut rt, "ctrl-tab");
    assert_eq!(files(&rt).1.as_deref(), Some(THIRD), "Tab again");
    hold(&mut rt, Mods::NONE);
    assert!(rt.state.palettes.open.is_none(), "closed");
    wait_for_front(&mut rt, THIRD);

    // From Find Action Ctrl is not held: letting another key go opens nothing, Enter does.
    rt.update(|s, tx| {
        crate::window::run_command(s, crate::navigation::SWITCHER, Vec::new(), tx).unwrap();
    });
    settle(&mut rt, 2);
    let shift = Mods {
        shift: true,
        ..Mods::NONE
    };
    hold(&mut rt, shift);
    hold(&mut rt, Mods::NONE);
    assert_eq!(files(&rt).1.as_deref(), Some(MAIN), "still open");
    press_keys(&mut rt, "enter");
    assert!(rt.state.palettes.open.is_none());
    wait_for_front(&mut rt, MAIN);
}

/// UI-3 (`main`: `ui3_ctrl_shift_tab_goes_up_the_switcher`): it opens with the last file highlighted and goes up; with
/// only Ctrl down again.
#[test]
fn rs1_ui3_ctrl_shift_tab_goes_up_the_switcher() {
    let (_project, mut rt) = window();
    for path in [THIRD, OTHER, MAIN] {
        open_file(&mut rt, path);
    }
    hold(&mut rt, CTRL_SHIFT);
    press_keys(&mut rt, "ctrl-shift-tab");
    assert_eq!(files(&rt).1.as_deref(), Some(THIRD), "the last file");
    press_keys(&mut rt, "ctrl-shift-tab");
    assert_eq!(files(&rt).1.as_deref(), Some(OTHER), "up");
    hold(&mut rt, CTRL);
    press_keys(&mut rt, "ctrl-tab");
    assert_eq!(files(&rt).1.as_deref(), Some(THIRD), "down again");
    hold(&mut rt, CTRL_SHIFT);
    press_keys(&mut rt, "ctrl-shift-tab");
    hold(&mut rt, Mods::NONE);
    wait_for_front(&mut rt, OTHER);
    assert!(rt.state.palettes.open.is_none(), "closed");
}

/// UI-3: without an open file the Switcher says so, and letting Ctrl go closes it.
#[test]
fn rs1_ui3_the_switcher_without_files_says_so() {
    let (_project, mut rt) = window();
    hold(&mut rt, CTRL);
    press_keys(&mut rt, "ctrl-tab");
    assert_eq!(note(&rt).as_deref(), Some("No file is open"));
    hold(&mut rt, Mods::NONE);
    assert!(rt.state.palettes.open.is_none());
}

/// UI-3 (`main`: `ui3_a_closed_tab_opens_again_where_its_caret_was`): the tab that was closed last first, then the one
/// before; a tab that is open again is not opened twice.
#[test]
fn rs1_ui3_a_closed_tab_opens_again_where_its_caret_was() {
    let (_project, mut rt) = window();
    for path in [MAIN, THIRD, OTHER] {
        open_file(&mut rt, path);
    }
    click_at(&mut rt, 3, 4);
    close(&mut rt, THIRD);
    close(&mut rt, OTHER);
    let reopen = |rt: &mut Runtime<State>| {
        rt.update(|s, tx| {
            let command = crate::navigation::REOPEN_CLOSED_TAB;
            crate::window::run_command(s, command, Vec::new(), tx).unwrap();
        });
    };
    reopen(&mut rt);
    wait_for_front(&mut rt, OTHER);
    assert_eq!(caret(&rt), at(OTHER, 3, 4), "where the caret was");
    reopen(&mut rt);
    wait_for_front(&mut rt, THIRD);
    reopen(&mut rt);
    settle(&mut rt, 5);
    assert_eq!(rt.state.editor.tabs.len(), 3, "nothing else was closed");
    // Opened by hand meanwhile: the one closed before it is next.
    close(&mut rt, MAIN);
    close(&mut rt, OTHER);
    open_file(&mut rt, OTHER);
    reopen(&mut rt);
    wait_for_front(&mut rt, MAIN);
}

/// The rows of the palettes of files look as their names: a click on one opens it.
#[test]
fn rs1_ui3_a_click_on_a_row_of_the_switcher_opens_it() {
    let (_project, mut rt) = window();
    for path in [THIRD, OTHER, MAIN] {
        open_file(&mut rt, path);
    }
    rt.update(|s, tx| {
        crate::window::run_command(s, crate::navigation::SWITCHER, Vec::new(), tx).unwrap();
    });
    settle(&mut rt, 30);
    let row = element_text(&rt, "palette-row-2").expect("the third row");
    assert!(row.contains("third.ts src"), "{row}");
    click(&mut rt, "palette-row-2");
    wait_for_front(&mut rt, THIRD);
}

/// N3, NV-16: the next run gets the place where the person is only when no document is in front: a tab that comes back
/// has its own caret.
#[test]
fn n3_nv16_the_place_of_a_tab_comes_with_the_tab() {
    let (_project, mut rt) = window();
    open_file(&mut rt, MAIN);
    click_at(&mut rt, 7, 3);
    let here = |rt: &Runtime<State>, is_open: bool| {
        let kept = rt.state.editor.history.borrow().kept(is_open);
        kept.here.map(|place| (place.path, place.position))
    };
    assert_eq!(here(&rt, true), None);
    close(&mut rt, MAIN);
    assert_eq!(here(&rt, false), Some((MAIN.into(), Position::new(7, 3))));
}
