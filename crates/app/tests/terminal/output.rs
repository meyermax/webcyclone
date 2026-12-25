//! What is done with the output of a program (R6, RN-31, docs/decisions/0202): it stops and goes on, and its end comes into
//! sight.

use webcyclone_builtin_terminal::{PAUSE, SCROLL_TO_END};

use super::*;

const PAUSED: &str = "The output is paused";

fn frames(rt: &mut Runtime<Host>) {
    for _ in 0..20 {
        rt.frame(1. / 60.);
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn is_paused(rt: &Runtime<Host>) -> bool {
    status(rt).is_some_and(|status| status.starts_with(PAUSED))
}

/// RN-31: while the output is paused the screen stays as it is and says so, and nothing of the output is lost; the same
/// command or anything that is typed lets it go on.
#[test]
fn r6_rn31_the_output_stops_and_goes_on() {
    let project = project();
    let mut rt = open(&project);
    played().say("before\r\n");
    wait_for_screen(&mut rt, "before");
    rt.state.execute(PAUSE, Vec::new());
    wait(&mut rt, "the pause", |rt| is_paused(rt));
    played().say("one\r\n");
    played().say("two\r\n");
    frames(&mut rt);
    assert!(!screen(&rt).contains("one"), "{}", screen(&rt));
    rt.state.execute(PAUSE, Vec::new());
    wait_for_screen(&mut rt, "two");
    assert!(screen(&rt).contains("one") && !is_paused(&rt));

    rt.state.execute(PAUSE, Vec::new());
    wait(&mut rt, "the pause", |rt| is_paused(rt));
    focus(&mut rt);
    type_text(&mut rt, "x");
    played().say("three\r\n");
    wait_for_screen(&mut rt, "three");
    assert!(!is_paused(&rt));
}

/// RN-31: a tab that closes while its output is paused reads its program to the end, as any other.
#[test]
fn r6_a_paused_tab_closes() {
    let project = project();
    let mut rt = open(&project);
    rt.state.execute(PAUSE, Vec::new());
    wait(&mut rt, "the pause", |rt| is_paused(rt));
    played().say("more\r\n");
    frames(&mut rt);
    rt.state.execute("terminal.new-tab", Vec::new());
    wait(&mut rt, "the new tab", |rt| tabs(rt).len() == 2);
    assert!(!is_paused(&rt), "the other terminal writes");
    rt.state.execute("terminal.previous-tab", Vec::new());
    wait(&mut rt, "the paused one", |rt| is_paused(rt));
    rt.state.execute("terminal.close-tab", Vec::new());
    wait(&mut rt, "one tab", |rt| tabs(rt).len() == 1);
    wait(&mut rt, "one program", |_| played().running().len() == 1);
}

/// RN-31: Scroll to the End brings the last lines back after the person looked at the earlier ones.
#[test]
fn r6_rn31_the_end_of_the_output() {
    let project = project();
    let mut rt = open(&project);
    let lines: String = (0..300).map(|line| format!("line {line}.\r\n")).collect();
    played().say(&lines);
    wait_for_screen(&mut rt, "line 299.");
    focus(&mut rt);
    let shift = Mods {
        shift: true,
        ..Mods::NONE
    };
    rt.key(KeyEvent {
        key: Key::Home,
        mods: shift,
    });
    wait(&mut rt, "the first lines", |rt| {
        !screen(rt).contains("line 299.")
    });
    rt.state.execute(SCROLL_TO_END, Vec::new());
    wait_for_screen(&mut rt, "line 299.");
}
