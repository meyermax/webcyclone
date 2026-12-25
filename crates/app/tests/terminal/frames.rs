//! The frames of a stack trace (R19, RN-30, RN-125, docs/decisions/0202), in the whole window of the program: Up and Down the
//! Stack Trace by the keys of the next occurrence, and a trace from the clipboard in a tab of its own.

use webcyclone_builtin_terminal::ANALYZE;
use webcyclone_ui::{
    State,
    testing::{press_keys, settle},
};

use super::{
    editor_tab::{execute, until, window},
    *,
};

const CODE: &str = "one\ntwo\nthree\nfour\n";
/// What a program wrote, with a path that is no frame, one that is not there and one with its whole way.
const TRACE: &str = "\r\nsaw src/a.ts\r\nError: no\r\n    at a (src/a.ts:2:1)\r\n    at gone (src/gone.ts:1:1)\r\n    \
     at b (src/b.ts:4:2)\r\n    at node:internal/main:28:49\r\ndone\r\n";

fn with_code() -> TestProject {
    project().file("src/a.ts", CODE).file("src/b.ts", CODE)
}

/// Waits until this file is in front with the caret in this line, from zero.
fn at(rt: &mut Runtime<State>, path: &str, line: usize) {
    until(rt, &format!("{path}:{line}"), |rt| {
        let tab = rt.state.editor.front();
        tab.is_some_and(|tab| tab.name == path && tab.caret_line == line)
    });
    settle(rt, 2);
}

/// RN-30: the keys go from the last frame up and down again, first from the terminal, then from the editor that the frame
/// opened in; a line without a place is no frame.
#[test]
fn r19_rn30_the_keys_go_through_the_frames() {
    let project = with_code();
    let mut rt = window(&project);
    played().say(TRACE);
    until(&mut rt, "the trace", |rt| {
        screen_of(rt, SCREEN).contains("done")
    });
    press_keys(&mut rt, "alt-cmd-up");
    at(&mut rt, "src/b.ts", 3);
    // The file of the next one is not there: the one after it opens.
    press_keys(&mut rt, "alt-cmd-up");
    settle(&mut rt, 30);
    press_keys(&mut rt, "alt-cmd-up");
    at(&mut rt, "src/a.ts", 1);
    press_keys(&mut rt, "alt-cmd-up");
    settle(&mut rt, 30);
    at(&mut rt, "src/a.ts", 1);
    press_keys(&mut rt, "alt-cmd-down");
    settle(&mut rt, 30);
    press_keys(&mut rt, "alt-cmd-down");
    at(&mut rt, "src/b.ts", 3);
}

/// RN-125: the text of the clipboard is shown in a tab of its own, unfolded when a log has it in one line; its frames open as
/// any others, nothing runs in the tab, and it is not there in the next run.
#[test]
fn r19_rn125_a_trace_from_the_clipboard() {
    let project = with_code();
    let mut rt = window(&project);
    let clipboard = rune::clipboard::memory();
    rt.use_clipboard(&clipboard);
    let programs = played().running().len();
    clipboard.set_text(r"Error: x\n    at a (src/a.ts:3:1)\n    at main (src/b.ts:2:1)");
    execute(&rt, ANALYZE, Vec::new());
    until(&mut rt, "the trace", |rt| {
        tabs(rt).last().is_some_and(|tab| tab == "Stack Trace*")
            && screen_of(rt, SCREEN).contains("at main (src/b.ts:2:1)")
    });
    let screen = screen_of(&rt, SCREEN);
    let lines: Vec<&str> = screen.lines().map(str::trim).collect();
    assert_eq!(lines[..2], ["Error: x", "at a (src/a.ts:3:1)"]);
    assert_eq!(played().running().len(), programs, "no program is started");
    press_keys(&mut rt, "alt-cmd-up");
    at(&mut rt, "src/b.ts", 1);
    press_keys(&mut rt, "alt-cmd-up");
    at(&mut rt, "src/a.ts", 2);

    webcyclone_ui::testing::quit(&mut rt.state);
    drop(rt);
    let deadline = Instant::now() + Duration::from_secs(20);
    while !played().running().is_empty() {
        assert!(Instant::now() < deadline, "a shell goes on");
        std::thread::sleep(Duration::from_millis(5));
    }
    let rt = window(&project);
    assert!(!tabs(&rt).iter().any(|tab| tab.starts_with("Stack Trace")));
}
