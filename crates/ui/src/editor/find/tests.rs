//! The search in the file in the window of a project (E13, E14, E34; docs/decisions/0179): the keys, the panel and the
//! text. What is found and what the commands do with it is tested in [`super::session`] and [`super::query`].

use rune::{Caret, Color, Ime, Key, KeyEvent, Mods, PhysicalInput, Runtime};
use webcyclone_view_api::{CHECKED, SELECTED, UNCHECKED};

use super::{
    COMMANDS, CONTEXT, FIND_NEXT, FIND_PREVIOUS, Switch,
    history::{LIST, row_key},
    panel, selected,
    session::Pending,
    view::{
        self, ADD_NEXT, CLOSE, COUNTER, EXCLUDE, MATCH_CASE, NEXT, PANEL, PRESERVE_CASE, PREVIOUS,
        QUERY, REGEX, REGEX_HELP, REPLACE, REPLACE_ALL, REPLACEMENT, REPLACEMENT_SAYS, WHOLE_WORDS,
    },
};
use crate::{
    editor::{
        Tab,
        kinds::protection::FILE_ID,
        splits::commands::SPLIT_RIGHT,
        tests::{done, front_text, id_of, open, press, run, window},
        view::{PAD_X, PAD_Y, scroll_key, text_key},
    },
    testing::{
        TestProject, click, element, element_text, focused, press_keys, rect, select, settle,
        type_text, wait_until,
    },
    window::State,
};

fn front(rt: &Runtime<State>) -> &Tab {
    rt.state.editor.front().expect("a tab")
}

/// Waits until the search has its answer, and the window shows it.
fn found(rt: &mut Runtime<State>) {
    settle(rt, 2);
    wait_until(rt, "the search ended", |s| {
        let panel = s
            .editor
            .front()
            .and_then(|tab| tab.parts.find.panel.as_ref());
        panel.is_none_or(|panel| !panel.session.is_searching())
    });
    settle(rt, 2);
}

/// Whether the text of the tab in front has the focus.
fn is_in_the_text(rt: &Runtime<State>) -> bool {
    front(rt).edit.focused
}

/// The text that is selected, and the byte it starts at.
fn selection(rt: &Runtime<State>) -> (usize, String) {
    let tab = front(rt);
    let range = selected(tab);
    (range.start, tab.edit.text[range].to_owned())
}

fn counter(rt: &Runtime<State>) -> String {
    element(rt, COUNTER).label.unwrap_or_default()
}

fn is_open(rt: &Runtime<State>) -> bool {
    panel(front(rt)).is_some()
}

/// A project with one file, open.
fn opened(text: &str) -> (TestProject, Runtime<State>) {
    let project = TestProject::new().file("a.ts", text);
    let mut rt = window(&project);
    open(&mut rt, "a.ts");
    (project, rt)
}

/// ED-3, E13: Cmd+F opens the panel with the focus in its field; the first match after the caret is selected while the
/// query is typed; Enter and Cmd+G go to the next one, with Shift to the one before; Escape gives the focus back to the
/// text with the match selected, and Cmd+G goes on without the panel.
#[test]
fn e13_ed3_the_keys_go_from_match_to_match() {
    let (_project, mut rt) = opened("one two\nTwo three\ntwo\n");
    let first_line = 1..1;
    select(&mut rt, first_line);
    press_keys(&mut rt, "cmd-f");
    settle(&mut rt, 2);
    assert_eq!(focused(&mut rt).as_deref(), Some(QUERY));
    assert_eq!(counter(&rt), "", "nothing is searched for");
    type_text(&mut rt, "two");
    found(&mut rt);
    assert_eq!(selection(&rt), (4, "two".into()));
    assert_eq!(counter(&rt), "1/3");
    assert_eq!(front_text(&rt), "one two\nTwo three\ntwo\n");
    press(&mut rt, Key::Enter, Mods::NONE);
    found(&mut rt);
    assert_eq!(selection(&rt), (8, "Two".into()));
    press_keys(&mut rt, "cmd-g");
    found(&mut rt);
    assert_eq!((selection(&rt).0, counter(&rt)), (18, "3/3".into()));
    press_keys(&mut rt, "cmd-g");
    found(&mut rt);
    assert_eq!(selection(&rt).0, 4, "round the end of the text");
    press_keys(&mut rt, "cmd-shift-g");
    found(&mut rt);
    assert_eq!(selection(&rt).0, 18);
    press(&mut rt, Key::Enter, Mods::SHIFT);
    found(&mut rt);
    assert_eq!(selection(&rt).0, 8);
    press(&mut rt, Key::Escape, Mods::NONE);
    settle(&mut rt, 2);
    assert!(!is_open(&rt));
    assert_eq!(element_text(&rt, PANEL), None);
    assert!(is_in_the_text(&rt));
    assert_eq!(selection(&rt), (8, "Two".into()));
    press_keys(&mut rt, "cmd-g");
    found(&mut rt);
    assert_eq!(selection(&rt).0, 18, "without the panel");
}

/// The word of the owner of 2026-12-30: a press in the text while the field of a jump has the focus puts the caret under the
/// pointer, however far the text is scrolled, and a hand that shakes selects nothing. The window is built anew between the
/// press and the first move of the pointer; till its revision b364d12e Rune then read the place as if nothing were scrolled.
#[test]
fn e13_a_press_after_a_jump_is_where_the_pointer_is() {
    const LINE: usize = "const row_300 = 1;\n".len();
    let text: String = (1..=600)
        .map(|row| format!("const row_{row:03} = 1;\n"))
        .collect();
    let (_project, mut rt) = opened(&text);
    for (keys, typed) in [("cmd-f", "row_300"), ("cmd-l", "400")] {
        press_keys(&mut rt, keys);
        settle(&mut rt, 2);
        type_text(&mut rt, typed);
        found(&mut rt);
        if keys == "cmd-l" {
            press_keys(&mut rt, "enter");
            settle(&mut rt, 2);
        }
        let caret = selection(&rt).0;
        let id = front(&rt).id;
        let [x, y, ..] = rect(&rt, &text_key(id));
        let viewport = rect(&rt, &scroll_key(id));
        assert!(viewport[1] - y > 1000., "{keys}: the text is scrolled");
        // Two lines under the caret, before the fifth character.
        let (line, column) = (caret / LINE + 2, 4);
        let style = rt.state.code_font.style();
        let y = y + PAD_Y + (line as f32 + 0.5) * style.line_px();
        let x = x + PAD_X + column as f32 * rune::text::advance("0", style) + 1.;
        rt.pointer_move(x, y);
        settle(&mut rt, 1);
        rt.pointer_down(x, y);
        rt.physical_input(PhysicalInput::Modifiers(Mods::NONE));
        rt.pointer_move(x + 0.3, y + 0.3);
        settle(&mut rt, 1);
        rt.pointer_up(x + 0.3, y + 0.3);
        settle(&mut rt, 2);
        let pressed = line * LINE + column;
        assert_eq!(selection(&rt), (pressed, String::new()), "{keys}");
        assert!(is_in_the_text(&rt), "{keys}");
    }
}

/// E13: what is selected is the query, several lines too; the query of the last search is there again without a
/// selection, selected, so that typing replaces it.
#[test]
fn e13_the_selection_is_the_query() {
    let (_project, mut rt) = opened("a.b\nacb\na.b\nacb\n");
    select(&mut rt, 0..3);
    press_keys(&mut rt, "cmd-f");
    found(&mut rt);
    assert_eq!(counter(&rt), "1/2");
    press(&mut rt, Key::Escape, Mods::NONE);
    select(&mut rt, 4..11);
    press_keys(&mut rt, "cmd-f");
    found(&mut rt);
    let query = |rt: &Runtime<State>| panel(front(rt)).unwrap().query.text.clone();
    assert_eq!(query(&rt), "acb\na.b");
    assert_eq!(counter(&rt), "1/1");
    press(&mut rt, Key::Escape, Mods::NONE);
    select(&mut rt, 0..1);
    press_keys(&mut rt, "cmd-f");
    found(&mut rt);
    press(&mut rt, Key::Escape, Mods::NONE);
    select(&mut rt, 5..5);
    press_keys(&mut rt, "cmd-f");
    found(&mut rt);
    assert_eq!(query(&rt), "a");
    assert_eq!(selection(&rt), (5, String::new()), "the caret stays");
    type_text(&mut rt, "b");
    found(&mut rt);
    assert_eq!((query(&rt), selection(&rt).0), ("b".into(), 6));
}

/// E13, ED-69: the switches of the case and of whole words have keys that type no sign in the field, and buttons that
/// leave the focus there.
#[test]
fn e13_the_switches_have_keys_and_buttons() {
    let (_project, mut rt) = opened("user User users\n");
    press_keys(&mut rt, "cmd-f");
    type_text(&mut rt, "user");
    found(&mut rt);
    assert_eq!(counter(&rt), "1/3");
    press_keys(&mut rt, "alt-c");
    found(&mut rt);
    assert_eq!(counter(&rt), "1/2");
    press_keys(&mut rt, "alt-w");
    found(&mut rt);
    assert_eq!(counter(&rt), "1/1");
    assert_eq!(panel(front(&rt)).unwrap().query.text, "user");
    click(&mut rt, MATCH_CASE);
    found(&mut rt);
    assert_eq!(counter(&rt), "1/2");
    assert_eq!(focused(&mut rt).as_deref(), Some(QUERY));
    click(&mut rt, WHOLE_WORDS);
    found(&mut rt);
    assert_eq!(counter(&rt), "1/3");
    click(&mut rt, NEXT);
    found(&mut rt);
    assert_eq!(counter(&rt), "2/3");
    click(&mut rt, PREVIOUS);
    found(&mut rt);
    assert_eq!(counter(&rt), "1/3");
    click(&mut rt, CLOSE);
    settle(&mut rt, 2);
    assert!(!is_open(&rt));
    // In the text the keys are signs of the keyboard again.
    press_keys(&mut rt, "alt-c");
    settle(&mut rt, 2);
    assert_ne!(front_text(&rt), "user User users\n");
}

/// E13, ED-69: Alt+X and the button turn regular expressions on; one that cannot be read says why, and the caret stays
/// where the search began. What is selected is found as it is.
#[test]
fn e13_ed69_regular_expressions_are_a_switch() {
    let (_project, mut rt) = opened("a.b a1 axb a22\n");
    press_keys(&mut rt, "cmd-f");
    type_text(&mut rt, r"a\d+");
    found(&mut rt);
    assert_eq!(counter(&rt), "0 results");
    assert_eq!(element_text(&rt, REGEX_HELP), None);
    press_keys(&mut rt, "alt-x");
    found(&mut rt);
    assert_eq!(
        (counter(&rt), selection(&rt)),
        ("1/2".into(), (4, "a1".into()))
    );
    assert!(element(&rt, REGEX_HELP).label.unwrap().contains("$1"));
    press_keys(&mut rt, "cmd-g");
    found(&mut rt);
    assert_eq!(selection(&rt), (11, "a22".into()));
    type_text(&mut rt, "(");
    found(&mut rt);
    assert_eq!(counter(&rt), "Bad pattern: unclosed group");
    assert_eq!(selection(&rt).1, "");
    press(&mut rt, Key::Escape, Mods::NONE);
    select(&mut rt, 0..3);
    press_keys(&mut rt, "cmd-f");
    found(&mut rt);
    assert_eq!(panel(front(&rt)).unwrap().query.text, r"a\.b");
    assert_eq!((counter(&rt), selection(&rt).0), ("1/1".into(), 0));
    click(&mut rt, REGEX);
    found(&mut rt);
    assert_eq!(counter(&rt), "0 results", "the text itself is not there");
    assert_eq!(focused(&mut rt).as_deref(), Some(QUERY));
}

/// E13: a query that is nowhere says so and gives the caret back to where the search began.
#[test]
fn e13_a_query_that_is_nowhere_says_so() {
    let (_project, mut rt) = opened("one two\n");
    select(&mut rt, 2..2);
    press_keys(&mut rt, "cmd-f");
    type_text(&mut rt, "tw");
    found(&mut rt);
    assert_eq!(selection(&rt).0, 4);
    type_text(&mut rt, "x");
    found(&mut rt);
    assert_eq!(counter(&rt), "0 results");
    assert_eq!(selection(&rt), (2, String::new()));
}

/// E13, NFR-1: only the matches of the lines in sight are drawn, however long the text is, and none without the panel.
#[test]
fn e13_only_the_matches_in_sight_are_drawn() {
    let (_project, mut rt) = opened(&"let ab = ab;\n".repeat(5000));
    let drawn = |rt: &Runtime<State>| view::matches(&rt.state, front(rt));
    press_keys(&mut rt, "cmd-f");
    type_text(&mut rt, "ab");
    found(&mut rt);
    assert_eq!(counter(&rt), "1/10000");
    let shown = drawn(&rt);
    let framed = shown.iter().filter(|match_| match_.ring.is_some());
    assert_eq!(framed.map(|match_| match_.start).collect::<Vec<_>>(), [4]);
    assert!((20..600).contains(&shown.len()), "{}", shown.len());
    // The last one: the text is scrolled there.
    press_keys(&mut rt, "cmd-shift-g");
    found(&mut rt);
    wait_until(&mut rt, "the text is scrolled", |s| {
        s.editor.front().is_some_and(|tab| tab.scroll.get()[1] > 0.)
    });
    settle(&mut rt, 3);
    let shown = drawn(&rt);
    let last = "let ab = ab;\n".len() * 4999 + 9;
    assert!(shown.iter().any(|match_| match_.start as usize == last));
    assert!((20..600).contains(&shown.len()), "{}", shown.len());
    press(&mut rt, Key::Escape, Mods::NONE);
    assert!(drawn(&rt).is_empty());
}

/// E13, NFR-1: a line may be a whole file: so many of its matches are drawn and no more.
#[test]
fn e13_a_long_line_has_so_many_matches_drawn() {
    let (_project, mut rt) = opened(&"ab ".repeat(2500));
    press_keys(&mut rt, "cmd-f");
    type_text(&mut rt, "ab");
    found(&mut rt);
    assert_eq!(counter(&rt), "1/2500");
    assert_eq!(view::matches(&rt.state, front(&rt)).len(), 2000);
}

/// E13: between an edit and the next frame the matches are the ones of the text before it: they are not drawn, and Find
/// Next waits for the new ones.
#[test]
fn e13_find_next_waits_for_the_new_text() {
    let (_project, mut rt) = opened("ab cd ab\n");
    press_keys(&mut rt, "cmd-f");
    type_text(&mut rt, "cd");
    found(&mut rt);
    assert_eq!(selection(&rt).0, 3);
    rt.update(|s, _| {
        let edit = &mut s.editor.front_mut().expect("a tab").edit;
        edit.set_selection(0, 0);
        edit.insert("ab ");
        s.editor.touched();
        let tab = s.editor.front().expect("a tab");
        assert!(view::matches(s, tab).is_empty());
        assert_eq!(super::run(&mut s.editor, FIND_NEXT), Some(true));
    });
    found(&mut rt);
    assert_eq!(selection(&rt), (6, "cd".into()));
}

/// E13, PL-7: while an input method writes, nothing is selected: what it puts in would take the place of the match.
#[test]
fn e13_pl7_nothing_is_selected_behind_an_input_method() {
    let (_project, mut rt) = opened("ab cd ab cd\n");
    press_keys(&mut rt, "cmd-f");
    type_text(&mut rt, "cd");
    found(&mut rt);
    let text = text_key(id_of(&rt, "a.ts"));
    click(&mut rt, &text);
    select(&mut rt, 0..0);
    rt.ime(Ime::Preedit("に".into(), Some((3, 3)), Vec::new()));
    settle(&mut rt, 2);
    assert!(front(&rt).is_composing());
    does(&mut rt, FIND_NEXT, false);
    does(&mut rt, super::NEXT_OF_WORD, false);
    assert_eq!((selection(&rt).1.as_str(), query(&rt)), ("", "cd".into()));
    // Asked for before the input method began.
    rt.update(|s, _| {
        let tab = s.editor.front_mut().expect("a tab");
        let (id, panel) = (tab.id, tab.parts.find.panel.as_mut());
        panel.expect("the panel").session.ask(Pending::Next);
        super::go_on(&mut s.editor, id, false);
    });
    found(&mut rt);
    assert!(front(&rt).is_composing());
    assert_eq!(selection(&rt).1, "");
    rt.ime(Ime::Commit("に".into()));
    found(&mut rt);
    assert_eq!(front_text(&rt), "にab cd ab cd\n");
    assert_eq!(selection(&rt), (3, String::new()));
    does(&mut rt, FIND_NEXT, true);
    assert_eq!(selection(&rt), (6, "cd".into()));
}

/// E13: an answer that comes between a key and its frame is about the text before the key: Find Next goes by the new one.
#[test]
fn e13_an_answer_about_the_text_before_is_not_used() {
    let (_project, mut rt) = opened("ab cd ab\n");
    press_keys(&mut rt, "cmd-f");
    type_text(&mut rt, "cd");
    found(&mut rt);
    press(&mut rt, Key::Escape, Mods::NONE);
    rt.update(|s, _| {
        assert_eq!(super::run(&mut s.editor, FIND_NEXT), Some(true));
        let edit = &mut s.editor.front_mut().expect("a tab").edit;
        edit.set_selection(0, 0);
        edit.insert("ab ");
        s.editor.touched();
        let answered = (0..5000).any(|_| {
            std::thread::sleep(std::time::Duration::from_millis(1));
            super::poll(s)
        });
        assert!(answered);
    });
    found(&mut rt);
    assert_eq!(selection(&rt), (6, "cd".into()));
}

/// E13, E34: Find on an open panel: the selected match is no new query, whatever its case; another selected text is one,
/// and is looked for everywhere. A closed panel forgets where it searched and gives the text the focus at once.
#[test]
fn e13_find_opens_the_panel_anew() {
    let (_project, mut rt) = opened("two Two cd two cd\n");
    press_keys(&mut rt, "cmd-f");
    type_text(&mut rt, "two");
    found(&mut rt);
    press_keys(&mut rt, "cmd-g");
    found(&mut rt);
    assert_eq!(selection(&rt), (4, "Two".into()));
    press_keys(&mut rt, "cmd-f");
    found(&mut rt);
    assert_eq!((query(&rt), counter(&rt)), ("two".into(), "2/3".into()));
    select(&mut rt, 0..8);
    press_keys(&mut rt, "ctrl-alt-e");
    found(&mut rt);
    assert_eq!(counter(&rt), "2 results");
    select(&mut rt, 8..10);
    press_keys(&mut rt, "cmd-f");
    found(&mut rt);
    assert_eq!((query(&rt), counter(&rt)), ("cd".into(), "1/2".into()));
    press_keys(&mut rt, "ctrl-alt-e");
    found(&mut rt);
    assert_eq!(counter(&rt), "1/1");
    rt.update(|s, _| {
        assert!(super::close(&mut s.editor));
        assert!(s.editor.front().expect("a tab").edit.focused);
    });
    select(&mut rt, 0..0);
    press_keys(&mut rt, "cmd-f");
    found(&mut rt);
    assert_eq!(counter(&rt), "2 results", "everywhere again");
}

/// E13, E11: Escape in the text leaves one of several carets first; the next one closes the panel, which searches
/// nothing from then on.
#[test]
fn e13_escape_closes_what_is_nearer_first() {
    let (_project, mut rt) = opened("ab ab\n");
    press_keys(&mut rt, "cmd-f");
    type_text(&mut rt, "ab");
    found(&mut rt);
    let text = text_key(id_of(&rt, "a.ts"));
    click(&mut rt, &text);
    rt.update(|s, _| {
        let edit = &mut s.editor.front_mut().expect("a tab").edit;
        edit.set_carets(Caret::caret(5), [Caret::caret(2)]);
        s.editor.touched();
    });
    settle(&mut rt, 2);
    press(&mut rt, Key::Escape, Mods::NONE);
    assert_eq!((selections(&rt).len(), is_open(&rt)), (1, true));
    press(&mut rt, Key::Escape, Mods::NONE);
    assert!(!is_open(&rt));
    type_text(&mut rt, "x");
    found(&mut rt);
    let tab = front(&rt);
    let closed = tab.parts.find.panel.as_ref().expect("it is kept");
    assert_eq!(closed.session.matches(&tab.snapshot), None);
}

/// E13, E34: Find Next without a query looks for the selected text as it is, also when the expressions are on.
#[test]
fn e13_ed69_a_selected_text_is_no_expression() {
    let (_project, mut rt) = opened("a.b axb a.b\n");
    press_keys(&mut rt, "cmd-f");
    press_keys(&mut rt, "alt-x");
    found(&mut rt);
    press(&mut rt, Key::Escape, Mods::NONE);
    select(&mut rt, 0..3);
    press_keys(&mut rt, "cmd-g");
    found(&mut rt);
    assert_eq!(selection(&rt), (8, "a.b".into()));
}

/// E13: with the panel open the text is edited as ever, and the matches follow it.
#[test]
fn e13_the_matches_follow_the_text() {
    let (_project, mut rt) = opened("ab ab\n");
    press_keys(&mut rt, "cmd-f");
    type_text(&mut rt, "ab");
    found(&mut rt);
    let text = text_key(id_of(&rt, "a.ts"));
    click(&mut rt, &text);
    select(&mut rt, 5..5);
    type_text(&mut rt, " ab");
    found(&mut rt);
    assert_eq!(front_text(&rt), "ab ab ab\n");
    assert!(is_open(&rt));
    assert_eq!(counter(&rt), "3 results");
    // Escape in the text closes the panel too.
    press(&mut rt, Key::Escape, Mods::NONE);
    settle(&mut rt, 2);
    assert!(!is_open(&rt));
}

/// E13: Find Next without a query looks for the word at the caret, and goes on with the last query in another tab, whose
/// panel is its own.
#[test]
fn e13_find_next_goes_on_with_the_last_query_in_every_tab() {
    let project = TestProject::new()
        .file("a.ts", "name; other; name;\n")
        .file("b.ts", "// name\n");
    let mut rt = window(&project);
    open(&mut rt, "a.ts");
    select(&mut rt, 2..2);
    press_keys(&mut rt, "cmd-g");
    found(&mut rt);
    assert_eq!(selection(&rt), (13, "name".into()));
    press_keys(&mut rt, "cmd-f");
    found(&mut rt);
    open(&mut rt, "b.ts");
    assert!(!is_open(&rt));
    press_keys(&mut rt, "cmd-g");
    found(&mut rt);
    assert_eq!(selection(&rt), (3, "name".into()));
    open(&mut rt, "a.ts");
    assert!(is_open(&rt), "the panel of its own tab stays");
    assert!(is_in_the_text(&rt));
}

/// E13, NAV-7: a match far away is a jump: Back returns to where the search began.
#[test]
fn e13_nav7_back_returns_from_a_far_match() {
    let text = format!("start\n{}zoo\n", "line\n".repeat(400));
    let (_project, mut rt) = opened(&text);
    select(&mut rt, 2..2);
    press_keys(&mut rt, "cmd-f");
    type_text(&mut rt, "zoo");
    found(&mut rt);
    assert_eq!(selection(&rt).1, "zoo");
    press(&mut rt, Key::Escape, Mods::NONE);
    settle(&mut rt, 2);
    run(&rt, crate::navigation::BACK, Vec::new());
    wait_until(&mut rt, "the caret is where the search began", |s| {
        s.editor.front().is_some_and(|tab| tab.edit.focus == 2)
    });
}

/// E13: the keys of editing work on the query while it has the focus, not on the text under the panel.
#[test]
fn e13_the_keys_of_editing_are_the_ones_of_the_field() {
    let (_project, mut rt) = opened("one two\n");
    let clipboard = rune::clipboard::memory();
    rt.use_clipboard(&clipboard);
    select(&mut rt, 0..3);
    press_keys(&mut rt, "cmd-f");
    found(&mut rt);
    press_keys(&mut rt, "cmd-a");
    press_keys(&mut rt, "cmd-x");
    settle(&mut rt, 2);
    let copied = clipboard.text().map(|text| text.to_string());
    assert_eq!(copied.as_deref(), Some("one"));
    let query = |rt: &Runtime<State>| panel(front(rt)).unwrap().query.text.clone();
    assert_eq!(query(&rt), "");
    press_keys(&mut rt, "cmd-v");
    found(&mut rt);
    assert_eq!(query(&rt), "one");
    press_keys(&mut rt, "cmd-z");
    found(&mut rt);
    assert_eq!(query(&rt), "");
    assert_eq!(front_text(&rt), "one two\n");
}

/// E13, UI-1: each command has a title, and the ones of the panel work in it only.
#[test]
fn e13_ui1_the_commands_have_titles() {
    let (_project, mut rt) = opened("ab\n");
    let of_buttons = COMMANDS.into_iter().filter(|(command, _, condition)| {
        condition.contains(CONTEXT) || [FIND_NEXT, FIND_PREVIOUS].contains(command)
    });
    for (command, title, _) in of_buttons {
        let said = super::title(command);
        assert!(!said.is_empty() && said != title, "{command}: {said}");
    }
    let has = |rt: &mut Runtime<State>| rt.active_key_context().has_tag(CONTEXT);
    assert!(!has(&mut rt));
    press_keys(&mut rt, "cmd-f");
    settle(&mut rt, 2);
    assert!(has(&mut rt));
    // A command of the panel in the text does nothing.
    press(&mut rt, Key::Escape, Mods::NONE);
    assert_eq!(
        super::run(&mut rt.state.editor, MATCH_CASE_COMMAND),
        Some(false)
    );
    assert_eq!(super::run(&mut rt.state.editor, FIND_NEXT), Some(true));
    assert_eq!(super::run(&mut rt.state.editor, "editor.save"), None);
}

const MATCH_CASE_COMMAND: &str = super::MATCH_CASE;

/// Runs a command as the keys and the buttons do; `works`: whether it has something to do there.
fn does(rt: &mut Runtime<State>, command: &'static str, works: bool) {
    rt.update(move |s, _| assert_eq!(super::run(&mut s.editor, command), Some(works)));
    found(rt);
}

/// One undo of the text in front.
fn undo(rt: &mut Runtime<State>) {
    rt.update(|s, _| {
        s.editor.front_mut().expect("a tab").edit.undo();
        s.editor.touched();
    });
    settle(rt, 2);
}

/// Opens Replace with the query and the replacement, as they are typed; the focus stays in the replacement.
fn replacing(rt: &mut Runtime<State>, query: &str, replacement: &str) {
    press_keys(rt, "cmd-r");
    settle(rt, 2);
    type_text(rt, query);
    found(rt);
    press(rt, Key::Tab, Mods::NONE);
    settle(rt, 2);
    assert_eq!(focused(rt).as_deref(), Some(REPLACEMENT));
    type_text(rt, replacement);
    settle(rt, 2);
}

/// E14, ED-71: the groups of the match go into the replacement, in another case too; a group that is not there says so
/// and replaces nothing.
#[test]
fn e14_ed71_the_groups_of_a_match_go_into_its_replacement() {
    let text = "on(click) on(key)\n";
    let (_project, mut rt) = opened(text);
    press_keys(&mut rt, "cmd-r");
    press_keys(&mut rt, "alt-x");
    type_text(&mut rt, r"on\((?<event>\w+)\)");
    found(&mut rt);
    press(&mut rt, Key::Tab, Mods::NONE);
    settle(&mut rt, 2);
    type_text(&mut rt, "$2");
    settle(&mut rt, 2);
    let says = |rt: &Runtime<State>| element(rt, REPLACEMENT_SAYS).label;
    assert_eq!(says(&rt).as_deref(), Some("Malformed replacement string"));
    click(&mut rt, REPLACE_ALL);
    found(&mut rt);
    assert_eq!(front_text(&rt), text);
    press(&mut rt, Key::Backspace, Mods::NONE);
    press(&mut rt, Key::Backspace, Mods::NONE);
    type_text(&mut rt, r"on\u${event}()");
    settle(&mut rt, 2);
    assert_eq!(element_text(&rt, REPLACEMENT_SAYS), None);
    press(&mut rt, Key::Enter, Mods::NONE);
    found(&mut rt);
    assert_eq!(front_text(&rt), "onClick() on(key)\n");
    assert_eq!(selection(&rt), (10, "on(key)".into()));
    click(&mut rt, REPLACE_ALL);
    found(&mut rt);
    assert_eq!(front_text(&rt), "onClick() onKey()\n");
}

/// E14: a match that is replaced by the same text goes on to the next one too.
#[test]
fn e14_the_same_text_goes_on() {
    let (_project, mut rt) = opened("cat dog cat\n");
    replacing(&mut rt, "cat", "cat");
    press(&mut rt, Key::Enter, Mods::NONE);
    found(&mut rt);
    assert_eq!(selection(&rt), (8, "cat".into()));
    assert_eq!(front_text(&rt), "cat dog cat\n");
}

/// E14: the next match is looked for after what was put in, wherever the caret of the selected match is; a match that is
/// replaced elsewhere leaves the caret at its place.
#[test]
fn e14_the_caret_goes_after_the_selected_match_only() {
    let (_project, mut rt) = opened("cat dog cat\n");
    replacing(&mut rt, "cat", "cats");
    rt.update(|s, _| {
        let edit = &mut s.editor.front_mut().expect("a tab").edit;
        edit.set_selection(3, 0);
    });
    press(&mut rt, Key::Enter, Mods::NONE);
    found(&mut rt);
    assert_eq!(front_text(&rt), "cats dog cat\n");
    assert_eq!(selection(&rt), (9, "cat".into()));
    let (_project, mut rt) = opened("one cat end\n");
    replacing(&mut rt, "cat", "bird");
    select(&mut rt, 9..9);
    click(&mut rt, REPLACE_ALL);
    found(&mut rt);
    assert_eq!(front_text(&rt), "one bird end\n");
    assert_eq!(selection(&rt), (10, String::new()));
}

/// E14: a selected word is the query of Replace; Tab goes from one field to the other, and a new line goes into the one
/// with the focus.
#[test]
fn e14_replace_takes_the_selected_word_and_has_two_fields() {
    let (_project, mut rt) = opened("cat dog cat\n");
    select(&mut rt, 0..3);
    press_keys(&mut rt, "cmd-r");
    found(&mut rt);
    assert_eq!((query(&rt), counter(&rt)), ("cat".into(), "1/2".into()));
    rt.update(|s, tx| {
        let tab = KeyEvent {
            key: Key::Tab,
            mods: Mods::NONE,
        };
        let has_the_focus = |s: &State| {
            let panel = panel(s.editor.front().expect("a tab")).expect("the panel");
            (panel.query.focused, panel.replacement.focused)
        };
        assert!(super::key(s, &tab, tx));
        assert_eq!(has_the_focus(s), (false, true));
        assert!(super::key(s, &tab, tx));
        assert_eq!(has_the_focus(s), (true, false));
        assert!(super::key(s, &tab, tx));
    });
    settle(&mut rt, 2);
    type_text(&mut rt, "a");
    press(&mut rt, Key::Enter, new_line());
    type_text(&mut rt, "b");
    let new = &panel(front(&rt)).expect("the panel").replacement.text;
    assert_eq!((new.as_str(), query(&rt)), ("a\nb", "cat".into()));
}

/// E14, E22: in a file of a library Replace asks first, and nothing goes on behind the question; after the answer the
/// match is replaced, and the others without a question.
#[test]
fn e14_e22_a_replacement_in_a_library_asks_first() {
    const LIBRARY: &str = "node_modules/lib/index.js";
    let project = TestProject::new().file(LIBRARY, "cat dog cat\n");
    let mut rt = window(&project);
    open(&mut rt, LIBRARY);
    replacing(&mut rt, "cat", "bird");
    press(&mut rt, Key::Enter, Mods::NONE);
    found(&mut rt);
    assert_eq!(front_text(&rt), "cat dog cat\n");
    assert_eq!(selection(&rt).0, 0, "the match the question is about");
    // The card springs in.
    settle(&mut rt, 30);
    click(&mut rt, FILE_ID);
    found(&mut rt);
    assert_eq!(front_text(&rt), "bird dog cat\n");
    click(&mut rt, REPLACE_ALL);
    found(&mut rt);
    assert_eq!(front_text(&rt), "bird dog bird\n");
}

/// E14: Cmd+R opens the panel with the replacement; Enter there replaces the match that is selected and goes to the next
/// one, one step of undo for each.
#[test]
fn e14_enter_replaces_and_goes_on() {
    let (_project, mut rt) = opened("cat dog cat dog cat\n");
    replacing(&mut rt, "cat", "bird");
    assert_eq!(counter(&rt), "1/3");
    press(&mut rt, Key::Enter, Mods::NONE);
    found(&mut rt);
    assert_eq!(front_text(&rt), "bird dog cat dog cat\n");
    assert_eq!(selection(&rt), (9, "cat".into()));
    assert_eq!(counter(&rt), "1/2");
    click(&mut rt, REPLACE);
    found(&mut rt);
    assert_eq!(front_text(&rt), "bird dog bird dog cat\n");
    assert_eq!(selection(&rt).0, 18);
    undo(&mut rt);
    assert_eq!(front_text(&rt), "bird dog cat dog cat\n");
    undo(&mut rt);
    assert_eq!(front_text(&rt), "cat dog cat dog cat\n");
    // Tab goes back to the query; Find closes the row of the replacement, and nothing is replaced without it.
    press(&mut rt, Key::Tab, Mods::NONE);
    settle(&mut rt, 2);
    assert_eq!(focused(&mut rt).as_deref(), Some(QUERY));
    press_keys(&mut rt, "cmd-f");
    found(&mut rt);
    assert_eq!(element_text(&rt, REPLACE_ALL), None);
    does(&mut rt, super::REPLACE_ALL, false);
    assert_eq!(front_text(&rt), "cat dog cat dog cat\n");
}

/// E14: Replace All replaces every match at once, one step of undo, and the caret stays where it was in the text; the
/// matches that are excluded stay.
#[test]
fn e14_replace_all_leaves_the_excluded_ones() {
    let (_project, mut rt) = opened("cat dog cat dog cat end\n");
    replacing(&mut rt, "cat", "bird");
    does(&mut rt, super::EXCLUDE, true);
    assert_eq!(selection(&rt).0, 8, "the next one");
    // The excluded one is pale, the selected one has the ground of the selection.
    let drawn = view::matches(&rt.state, front(&rt)).into_iter();
    let drawn: Vec<_> = drawn.map(|match_| (match_.start, match_.bg)).collect();
    let [(0, excluded), (8, selected), (16, other)] = drawn[..] else {
        panic!("{drawn:?}");
    };
    assert_eq!(selected, Color::TRANSPARENT);
    assert_ne!(excluded, other);
    assert_ne!(excluded, Color::TRANSPARENT);
    press_keys(&mut rt, "cmd-shift-g");
    found(&mut rt);
    let label = |rt: &Runtime<State>| element(rt, EXCLUDE).label.unwrap_or_default();
    assert_eq!(label(&rt), "Include");
    press_keys(&mut rt, "cmd-g");
    found(&mut rt);
    assert_eq!(label(&rt), "Exclude");
    does(&mut rt, super::REPLACE_ALL, true);
    assert_eq!(front_text(&rt), "cat dog bird dog bird end\n");
    assert_eq!(
        selection(&rt),
        (12, String::new()),
        "after the one it was at"
    );
    undo(&mut rt);
    assert_eq!(front_text(&rt), "cat dog cat dog cat end\n");
}

/// E14: Preserve Case writes the replacement in the case of each match; the switch is one for all the tabs.
#[test]
fn e14_the_case_of_a_match_is_kept() {
    let project = TestProject::new()
        .file("a.ts", "cat Cat CAT\n")
        .file("b.ts", "Cat\n");
    let mut rt = window(&project);
    open(&mut rt, "a.ts");
    replacing(&mut rt, "cat", "bird");
    let says = |rt: &Runtime<State>| element(rt, PRESERVE_CASE).test_id;
    assert_eq!(says(&rt).as_deref(), Some(UNCHECKED));
    click(&mut rt, PRESERVE_CASE);
    settle(&mut rt, 2);
    assert_eq!(says(&rt).as_deref(), Some(CHECKED));
    assert_eq!(panel(front(&rt)).unwrap().replacement.text, "bird");
    click(&mut rt, REPLACE_ALL);
    found(&mut rt);
    assert_eq!(front_text(&rt), "bird Bird BIRD\n");
    open(&mut rt, "b.ts");
    replacing(&mut rt, "cat", "bird");
    click(&mut rt, REPLACE_ALL);
    found(&mut rt);
    assert_eq!(front_text(&rt), "Bird\n");
    click(&mut rt, PRESERVE_CASE);
    undo(&mut rt);
    found(&mut rt);
    click(&mut rt, REPLACE_ALL);
    found(&mut rt);
    assert_eq!(front_text(&rt), "bird\n");
}

/// E14, E34: Replace with several lines selected works in them: the query stays as it was.
#[test]
fn e14_several_selected_lines_are_where_replace_works() {
    let (_project, mut rt) = opened("cat\ncat\ncat\n");
    select(&mut rt, 0..3);
    press_keys(&mut rt, "cmd-f");
    found(&mut rt);
    press(&mut rt, Key::Escape, Mods::NONE);
    select(&mut rt, 2..8);
    press_keys(&mut rt, "cmd-r");
    found(&mut rt);
    assert_eq!(panel(front(&rt)).unwrap().query.text, "cat");
    assert_eq!(
        counter(&rt),
        "1 result",
        "one is whole within the selection"
    );
    press(&mut rt, Key::Tab, Mods::NONE);
    type_text(&mut rt, "x");
    does(&mut rt, super::REPLACE_ALL, true);
    assert_eq!(front_text(&rt), "cat\nx\ncat\n");
}

fn query(rt: &Runtime<State>) -> String {
    panel(front(rt))
        .expect("the panel is open")
        .query
        .text
        .clone()
}

/// The selections of the text in front, the main one first.
fn selections(rt: &Runtime<State>) -> Vec<(usize, usize)> {
    let carets = front(rt).edit.carets().into_iter();
    carets.map(|caret| caret.range()).collect()
}

/// E34, ED-72: Search in Selection Only looks in what is selected when it goes on, also after the selection is a match.
#[test]
fn e34_ed72_the_search_stays_in_the_selection() {
    let (_project, mut rt) = opened("ab ab ab ab\n");
    press_keys(&mut rt, "cmd-f");
    type_text(&mut rt, "ab");
    found(&mut rt);
    assert_eq!(counter(&rt), "1/4");
    select(&mut rt, 2..8);
    press_keys(&mut rt, "ctrl-alt-e");
    found(&mut rt);
    assert_eq!(counter(&rt), "2 results");
    for place in [3, 6, 3] {
        press(&mut rt, Key::Enter, Mods::NONE);
        found(&mut rt);
        assert_eq!(selection(&rt).0, place);
    }
    press_keys(&mut rt, "ctrl-alt-e");
    found(&mut rt);
    assert_eq!(counter(&rt), "2/4");
}

/// E34, ED-73: Alt+Down lists what was searched for, the last one first; the arrows and Enter take one into the field,
/// Escape closes the list and not the panel.
#[test]
fn e34_ed73_the_queries_before_are_in_a_list() {
    let (_project, mut rt) = opened("one two\n");
    press_keys(&mut rt, "cmd-f");
    for typed in ["one", "two"] {
        press_keys(&mut rt, "cmd-a");
        type_text(&mut rt, typed);
        press(&mut rt, Key::Enter, Mods::NONE);
        found(&mut rt);
    }
    press(&mut rt, Key::Down, Mods::ALT);
    settle(&mut rt, 2);
    let label = |rt: &Runtime<State>, at| element(rt, &row_key(at)).label.unwrap_or_default();
    assert_eq!((label(&rt, 0), label(&rt, 1)), ("two".into(), "one".into()));
    press(&mut rt, Key::Escape, Mods::NONE);
    settle(&mut rt, 2);
    assert_eq!(element_text(&rt, LIST), None);
    assert!(is_open(&rt));
    press(&mut rt, Key::Down, Mods::ALT);
    press(&mut rt, Key::Down, Mods::NONE);
    press(&mut rt, Key::Enter, Mods::NONE);
    found(&mut rt);
    assert_eq!(query(&rt), "one");
    assert_eq!(selection(&rt), (0, "one".into()));
    assert_eq!(element_text(&rt, LIST), None);
    // A press takes a row; the texts of the replacement have a list of their own.
    click(&mut rt, view::HISTORY);
    settle(&mut rt, 2);
    click(&mut rt, &row_key(0));
    found(&mut rt);
    assert_eq!(query(&rt), "two");
    press_keys(&mut rt, "cmd-r");
    press(&mut rt, Key::Tab, Mods::NONE);
    settle(&mut rt, 2);
    press(&mut rt, Key::Down, Mods::ALT);
    settle(&mut rt, 2);
    assert_eq!(element_text(&rt, LIST), None, "nothing was replaced yet");
}

/// E34, ED-73: the replacements that were used have a list of their own, which goes into their field.
#[test]
fn e34_ed73_the_replacements_before_are_in_a_list() {
    let (_project, mut rt) = opened("cat cat\n");
    replacing(&mut rt, "cat", "bird");
    press(&mut rt, Key::Enter, Mods::NONE);
    found(&mut rt);
    press_keys(&mut rt, "cmd-a");
    type_text(&mut rt, "fox");
    press(&mut rt, Key::Down, Mods::ALT);
    settle(&mut rt, 2);
    assert_eq!(element(&rt, &row_key(0)).label.as_deref(), Some("bird"));
    press(&mut rt, Key::Enter, Mods::NONE);
    let new = &panel(front(&rt)).expect("the panel").replacement.text;
    assert_eq!((new.as_str(), query(&rt)), ("bird", "cat".into()));
}

/// E34, ED-73: a long list shows the rows around the selected one, which looks and says so; Up goes round to the last one.
#[test]
fn e34_ed73_a_long_list_follows_the_selected_row() {
    let (_project, mut rt) = opened("one\n");
    rt.update(|s, _| {
        for number in 0..12 {
            let query = format!("query {number}");
            s.editor.parts.find.queries.add(&query);
        }
    });
    press_keys(&mut rt, "cmd-f");
    press(&mut rt, Key::Down, Mods::ALT);
    settle(&mut rt, 2);
    let row = |rt: &Runtime<State>, at| element(rt, &row_key(at));
    assert_eq!(row(&rt, 0).label.as_deref(), Some("query 11"));
    assert_eq!(row(&rt, 0).test_id.as_deref(), Some(SELECTED));
    assert_eq!(row(&rt, 1).test_id, None);
    assert_ne!(row(&rt, 0).fill, row(&rt, 1).fill);
    assert_eq!(element_text(&rt, &row_key(10)), None);
    press(&mut rt, Key::Up, Mods::NONE);
    settle(&mut rt, 2);
    assert_eq!(row(&rt, 11).label.as_deref(), Some("query 0"));
    assert_eq!(row(&rt, 11).test_id.as_deref(), Some(SELECTED));
    assert_eq!(element_text(&rt, &row_key(1)), None);
    press(&mut rt, Key::Enter, Mods::NONE);
    assert_eq!(query(&rt), "query 0");
}

/// The keys of a new line in the fields: Cmd+Shift+Enter.
fn new_line() -> Mods {
    Mods {
        cmd: true,
        logo: cfg!(target_os = "macos"),
        ctrl: !cfg!(target_os = "macos"),
        shift: true,
        ..Mods::NONE
    }
}

/// E34, ED-74: several lines are pasted into a field that has one.
#[test]
fn e34_ed74_lines_are_pasted_into_a_field_of_one() {
    let (_project, mut rt) = opened("b\na\nb\n");
    let clipboard = rune::clipboard::memory();
    rt.use_clipboard(&clipboard);
    clipboard.set_text("a\r\nb");
    press_keys(&mut rt, "cmd-f");
    press_keys(&mut rt, "cmd-v");
    found(&mut rt);
    assert_eq!(query(&rt), "a\nb");
    assert_eq!((selection(&rt).0, counter(&rt)), (2, "1/1".into()));
}

/// E34, ED-74: a query has several lines: from the button, from Cmd+Shift+Enter and from the clipboard.
#[test]
fn e34_ed74_a_query_has_several_lines() {
    let (_project, mut rt) = opened("a\nb\na\nc\n");
    let clipboard = rune::clipboard::memory();
    rt.use_clipboard(&clipboard);
    press_keys(&mut rt, "cmd-f");
    type_text(&mut rt, "a");
    found(&mut rt);
    let height = rect(&rt, QUERY)[3];
    press(&mut rt, Key::Enter, new_line());
    type_text(&mut rt, "c");
    found(&mut rt);
    assert_eq!(query(&rt), "a\nc");
    assert_eq!((selection(&rt).0, counter(&rt)), (4, "1/1".into()));
    settle(&mut rt, 60);
    assert!(rect(&rt, QUERY)[3] > height, "both lines are seen");
    clipboard.set_text("a\r\nb");
    press_keys(&mut rt, "cmd-a");
    press_keys(&mut rt, "cmd-v");
    found(&mut rt);
    assert_eq!(query(&rt), "a\nb");
    assert_eq!(selection(&rt).0, 0);
    press_keys(&mut rt, "cmd-a");
    type_text(&mut rt, "b");
    click(&mut rt, view::NEW_LINE);
    found(&mut rt);
    assert_eq!(query(&rt), "b\n");
}

/// E34, ED-76: from the panel the matches get carets: one more with each press, or all of them, and then the text has the
/// focus.
#[test]
#[cfg(target_os = "macos")]
fn e34_ed76_the_matches_get_carets() {
    let (_project, mut rt) = opened("ab AB ab\n");
    press_keys(&mut rt, "cmd-f");
    type_text(&mut rt, "ab");
    found(&mut rt);
    press_keys(&mut rt, "ctrl-g");
    found(&mut rt);
    assert_eq!(
        selections(&rt),
        [(3, 5), (0, 2)],
        "in any case, as the panel says"
    );
    click(&mut rt, ADD_NEXT);
    found(&mut rt);
    assert_eq!(selections(&rt), [(6, 8), (0, 2), (3, 5)]);
    click(&mut rt, ADD_NEXT);
    found(&mut rt);
    assert_eq!(
        selections(&rt),
        [(6, 8), (0, 2), (3, 5)],
        "every match has its caret"
    );
    assert_eq!(focused(&mut rt).as_deref(), Some(QUERY));
    click(&mut rt, view::SELECT_ALL);
    found(&mut rt);
    assert!(!is_open(&rt));
    assert_eq!(selections(&rt).len(), 3);
    type_text(&mut rt, "x");
    settle(&mut rt, 2);
    assert_eq!(front_text(&rt), "x x x\n");
    // The keys do it from the panel too, and it closes.
    press_keys(&mut rt, "cmd-f");
    type_text(&mut rt, "X");
    found(&mut rt);
    press_keys(&mut rt, "ctrl-cmd-g");
    found(&mut rt);
    assert_eq!((selections(&rt).len(), is_open(&rt)), (3, false));
}

/// E34, ED-77: the word at the caret is looked for without the panel, as a whole word in its case; Find Next goes on with
/// it, and the switches of the panel stay as they were.
#[test]
fn e34_ed77_the_word_at_the_caret_is_looked_for() {
    let (_project, mut rt) = opened("id ids ID id\n");
    select(&mut rt, 1..1);
    let next = |rt: &mut Runtime<State>, command| {
        does(rt, command, true);
    };
    next(&mut rt, super::NEXT_OF_WORD);
    assert_eq!(selection(&rt), (10, "id".into()));
    next(&mut rt, super::NEXT_OF_WORD);
    assert_eq!(selection(&rt).0, 0, "round the end");
    next(&mut rt, super::NEXT_OF_WORD);
    assert_eq!(selection(&rt).0, 10, "still a whole word");
    next(&mut rt, super::NEXT_OF_WORD);
    assert_eq!(selection(&rt).0, 0);
    next(&mut rt, super::PREVIOUS_OF_WORD);
    assert_eq!(selection(&rt).0, 10);
    press_keys(&mut rt, "cmd-g");
    found(&mut rt);
    assert_eq!(selection(&rt).0, 0);
    assert!(!is_open(&rt));
    press_keys(&mut rt, "cmd-f");
    found(&mut rt);
    assert_eq!(query(&rt), "id");
    assert_eq!(counter(&rt), "1/4", "no switch is on");
    // The open panel takes the word with its switches.
    select(&mut rt, 8..8);
    next(&mut rt, super::NEXT_OF_WORD);
    assert_eq!((query(&rt), counter(&rt)), ("ID".into(), "1/1".into()));
    assert!(panel(front(&rt)).unwrap().is_on(Switch::WholeWords));
    // What is typed is what Find Next looks for from then on.
    press_keys(&mut rt, "alt-w");
    press_keys(&mut rt, "cmd-a");
    type_text(&mut rt, "ids");
    found(&mut rt);
    press(&mut rt, Key::Escape, Mods::NONE);
    select(&mut rt, 0..0);
    press_keys(&mut rt, "cmd-g");
    found(&mut rt);
    assert_eq!(selection(&rt), (3, "ids".into()));
}

/// Two splits with one document, `text`, whose left tab has the panel open with the query `ab`. The numbers of the tabs.
fn split(text: &str) -> (TestProject, Runtime<State>, u64, u64) {
    let (project, mut rt) = opened(text);
    press_keys(&mut rt, "cmd-f");
    type_text(&mut rt, "ab");
    found(&mut rt);
    let left = front(&rt).id;
    done(&mut rt, SPLIT_RIGHT);
    settle(&mut rt, 2);
    let right = front(&rt).id;
    assert_ne!(left, right);
    (project, rt, left, right)
}

/// What the panel of a tab looks for, and how many matches it has.
fn searched(rt: &mut Runtime<State>, tab: u64) -> (String, usize) {
    let of = move |s: &State| {
        let tab = s.editor.tab(tab)?;
        let panel = panel(tab)?;
        let matches = panel.session.matches(&tab.snapshot)?;
        Some((panel.query.text.clone(), matches.len()))
    };
    wait_until(rt, "the text of the split is searched", move |s| {
        of(s).is_some()
    });
    of(&rt.state).expect("the matches")
}

/// E13, E26, ED-29: each split has a panel of its own, and what is typed in one split is searched in the other too.
#[test]
fn e13_ed29_the_matches_follow_the_text_in_every_split() {
    let (_project, mut rt, left, right) = split("ab ab\n");
    let is_open_in = |rt: &Runtime<State>, tab| panel(rt.state.editor.tab(tab).unwrap()).is_some();
    assert!(is_open_in(&rt, left) && !is_open_in(&rt, right));
    assert!(is_in_the_text(&rt));
    select(&mut rt, 5..5);
    type_text(&mut rt, " ab");
    assert_eq!(front_text(&rt), "ab ab ab\n");
    assert_eq!(searched(&mut rt, left), ("ab".into(), 3));
    settle(&mut rt, 2);
    assert_eq!(counter(&rt), "1/3", "the split has its own selection");
}

/// E13, E26: a press in the field of the panel of another split goes over to that split, and the keys go to the field.
#[test]
fn e13_a_press_in_the_panel_goes_over_to_its_split() {
    let (_project, mut rt, left, right) = split("ab cd ab\n");
    press_keys(&mut rt, "cmd-f");
    press_keys(&mut rt, "cmd-a");
    type_text(&mut rt, "cd");
    press(&mut rt, Key::Enter, Mods::NONE);
    found(&mut rt);
    assert_eq!(searched(&mut rt, right), ("cd".into(), 1));
    assert_eq!(searched(&mut rt, left), ("ab".into(), 2));
    // Half of the window is too narrow for one row of buttons: the last one is seen all the same.
    let (panel, close) = (rect(&rt, PANEL), rect(&rt, CLOSE));
    assert!(
        close[0] + close[2] <= panel[0] + panel[2],
        "{close:?} {panel:?}"
    );
    assert!(
        close[1] + close[3] <= panel[1] + panel[3],
        "{close:?} {panel:?}"
    );
    // The list of the queries is under the field of its own split.
    press(&mut rt, Key::Down, Mods::ALT);
    settle(&mut rt, 2);
    let field = rect(&rt, &view::place(&rt.state, QUERY, right));
    assert_eq!(rect(&rt, LIST)[0], field[0]);
    assert_ne!(field, rect(&rt, &view::place(&rt.state, QUERY, left)));
    press(&mut rt, Key::Escape, Mods::NONE);
    let field = view::place(&rt.state, QUERY, left);
    click(&mut rt, &field);
    settle(&mut rt, 2);
    assert_eq!(front(&rt).id, left);
    assert_eq!(focused(&mut rt).as_deref(), Some(QUERY));
    assert!(!is_in_the_text(&rt));
    press_keys(&mut rt, "cmd-a");
    type_text(&mut rt, "b");
    found(&mut rt);
    assert_eq!(searched(&mut rt, left), ("b".into(), 2));
    assert_eq!(searched(&mut rt, right), ("cd".into(), 1));
    assert_eq!(front_text(&rt), "ab cd ab\n");

    // A button is about the text of its split too: the first one with the key is the one at the left.
    click(&mut rt, &text_key(right));
    settle(&mut rt, 2);
    assert_eq!(front(&rt).id, right);
    let before = selection(&rt);
    click(&mut rt, NEXT);
    found(&mut rt);
    assert_eq!(front(&rt).id, left);
    assert_eq!(selection(&rt).1, "b");
    let other = selected(rt.state.editor.tab(right).unwrap()).start;
    assert_eq!(other, before.0);
}
