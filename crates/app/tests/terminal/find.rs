//! The search in the output (U4, UI-144) and Shift+Enter (UI-153), docs/decisions/0190.

use webcyclone_builtin_terminal::{
    FIND, FIND_MATCH_CASE, FIND_NEXT, FIND_PREVIOUS,
    views::{FIND_BAR, FIND_CLOSE, FIND_COUNT, FIND_FIELD, find_button_key},
};

use super::*;

/// The words beside the field.
fn count(rt: &Runtime<Host>) -> String {
    let count = element(rt, FIND_COUNT);
    let name = count.as_ref().and_then(|count| count.get("name"));
    name.and_then(Value::as_str).unwrap_or_default().to_owned()
}

fn until_count(rt: &mut Runtime<Host>, expected: &str) {
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        rt.frame(1. / 60.);
        let count = count(rt);
        if count == expected {
            return;
        }
        assert!(Instant::now() < deadline, "{count:?}, not {expected:?}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// Opens the bar as its command does, and waits until the field has the keys.
fn open_the_bar(rt: &mut Runtime<Host>) {
    rt.state.execute(FIND, Vec::new());
    wait(rt, "the bar", |rt| rt.find(FIND_FIELD).is_some());
    for _ in 0..3 {
        rt.frame(1. / 60.);
    }
}

/// Forty lines with a needle in the first, the tenth and the last one, which has it in capitals.
fn hay() -> String {
    let line = |line: usize| match line {
        1 | 10 => format!("row {line} needle\r\n"),
        40 => format!("row {line} NEEDLE\r\n"),
        _ => format!("row {line}\r\n"),
    };
    (1..=40).map(line).collect()
}

/// UI-144: the whole scrollback is looked through as one types; Enter, Shift+Enter, the arrows, the commands and the
/// buttons go over the matches, the shell hears nothing of it, and Escape gives it the keys again.
#[test]
fn u4_ui144_the_bar_goes_over_the_matches_of_the_whole_output() {
    let project = project();
    let mut rt = open(&project);
    focus(&mut rt);
    played().say(&hay());
    wait_for_screen(&mut rt, "row 40");
    let size = played().running().last().unwrap().1;
    open_the_bar(&mut rt);
    assert_eq!(count(&rt), "", "nothing is looked for yet");
    type_text(&mut rt, "needle");
    until_count(&mut rt, "3/3");
    assert!(screen(&rt).contains("row 40 NEEDLE"));
    press(&mut rt, "enter");
    until_count(&mut rt, "1/3");
    wait_for_screen(&mut rt, "row 1 needle");
    press(&mut rt, "shift-enter");
    until_count(&mut rt, "3/3");
    press(&mut rt, "up");
    until_count(&mut rt, "2/3");
    wait_for_screen(&mut rt, "row 10 needle");
    press(&mut rt, "down");
    until_count(&mut rt, "3/3");
    rt.state.execute(FIND_NEXT, Vec::new());
    until_count(&mut rt, "1/3");
    rt.state.execute(FIND_PREVIOUS, Vec::new());
    until_count(&mut rt, "3/3");
    click(&mut rt, &find_button_key(FIND_NEXT));
    until_count(&mut rt, "1/3");
    click(&mut rt, &find_button_key(FIND_PREVIOUS));
    until_count(&mut rt, "3/3");

    // Match Case: by its button, its key and its command.
    click(&mut rt, &find_button_key(FIND_MATCH_CASE));
    until_count(&mut rt, "2/2");
    press(&mut rt, "alt-c");
    until_count(&mut rt, "2/3");
    rt.state.execute(FIND_MATCH_CASE, Vec::new());
    until_count(&mut rt, "2/2");
    // The buttons left the focus in the field.
    type_text(&mut rt, "s");
    until_count(&mut rt, "0 results");
    assert_eq!(played().typed(), "", "the shell heard nothing");
    assert_eq!(
        played().running().last().unwrap().1,
        size,
        "the program keeps its size"
    );

    press(&mut rt, "escape");
    wait(&mut rt, "no bar", |rt| rt.find(FIND_BAR).is_none());
    type_text(&mut rt, "ls");
    wait_for_typed(&mut rt, "ls");
    assert_eq!(played().typed(), "ls");

    // The next match without the bar opens it with the text from before, which is selected: another one takes its place.
    rt.state.execute(FIND_NEXT, Vec::new());
    until_count(&mut rt, "0 results");
    for _ in 0..3 {
        rt.frame(1. / 60.);
    }
    type_text(&mut rt, "row 7");
    until_count(&mut rt, "1/1");
    click(&mut rt, FIND_CLOSE);
    wait(&mut rt, "no bar", |rt| rt.find(FIND_BAR).is_none());
    type_text(&mut rt, "!");
    wait_for_typed(&mut rt, "ls!");
}

/// UI-144: what the program writes while the bar is open is looked through too, and the match in front stays.
#[test]
fn u4_ui144_the_search_goes_on_with_the_output() {
    let project = project();
    let mut rt = open(&project);
    focus(&mut rt);
    played().say(&hay());
    wait_for_screen(&mut rt, "row 40");
    open_the_bar(&mut rt);
    type_text(&mut rt, "needle");
    until_count(&mut rt, "3/3");
    for more in ["needle 41\r\n", "needle 42\r\n", "needle 43\r\n"] {
        played().say(more);
    }
    until_count(&mut rt, "3/6");
    // Clear takes the lines away, and the matches with them.
    rt.state.execute(CLEAR, Vec::new());
    until_count(&mut rt, "0 results");
}

/// UI-144: the bar is about the tab in front; one that comes to the front stays where it is.
#[test]
fn u4_ui144_the_bar_is_about_the_tab_in_front() {
    let project = project();
    let mut rt = open(&project);
    focus(&mut rt);
    played().say(&hay());
    wait_for_screen(&mut rt, "row 40");
    open_the_bar(&mut rt);
    type_text(&mut rt, "row 40");
    until_count(&mut rt, "1/1");
    rt.state.execute(NEW_TAB, Vec::new());
    until_count(&mut rt, "0 results");
    wait(&mut rt, "two shells", |_| played().running().len() == 2);
    played().say(&hay());
    until_count(&mut rt, "1 result");
    press(&mut rt, "enter");
    until_count(&mut rt, "1/1");
    rt.state.execute(PREVIOUS_TAB, Vec::new());
    wait(&mut rt, "the first tab", |rt| tabs(rt)[0].ends_with('*'));
    until_count(&mut rt, "1/1");
}

/// UI-144: what is selected in the output is looked for.
#[test]
fn u4_ui144_what_is_selected_is_looked_for() {
    let project = project();
    let mut rt = open(&project);
    played().say("\r\nneedle and needle\r\n");
    wait_for_screen(&mut rt, "needle and needle");
    let line = screen(&rt).lines().position(|line| line.contains("needle"));
    let line = line.unwrap();
    let (from, to) = (cell(&rt, line, 0), cell(&rt, line, 5));
    rt.pointer_down(from.0 - 3., from.1);
    rt.pointer_move(to.0 + 3., to.1);
    rt.pointer_up(to.0 + 3., to.1);
    rt.frame(1. / 60.);
    open_the_bar(&mut rt);
    until_count(&mut rt, "1/2");
    type_text(&mut rt, "and");
    until_count(&mut rt, "1/1");
}

/// UI-153: Shift+Enter is a new line for the programs that read it as Esc and Enter, such as Claude Code.
#[test]
fn u4_ui153_shift_enter_is_a_new_line() {
    let project = project();
    let mut rt = open(&project);
    focus(&mut rt);
    type_text(&mut rt, "one");
    press(&mut rt, "shift-enter");
    type_text(&mut rt, "two");
    press(&mut rt, "enter");
    wait_for_typed(&mut rt, "two\r");
    assert_eq!(played().typed(), "one\x1b\rtwo\r");
}
