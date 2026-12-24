//! The bar of the scrollback (E18): the one of the other windows, beside the screen of the terminal.

use rune::{ScrollBars, WheelEvent, rune_a11y::Action};
use webcyclone_builtin_terminal::views::HISTORY;

use super::*;

/// The window with the played shell, on a system that always shows the bars.
fn started(project: &TestProject) -> Runtime<Host> {
    let mut rt = open(project);
    rt.set_system_scroll_bars(ScrollBars::Always);
    rest(&mut rt);
    rt
}

/// The frames in which the thumb comes to its place: it glides to a new length.
fn rest(rt: &mut Runtime<Host>) {
    for _ in 0..60 {
        rt.frame(1. / 60.);
    }
}

/// The shell says the lines `from..=to`, and the last one is on the screen.
fn say_lines(rt: &mut Runtime<Host>, from: usize, to: usize) {
    let lines: String = (from..=to).map(|n| format!("line {n}\r\n")).collect();
    played().say(&lines);
    wait_for_screen(rt, &format!("line {to}"));
    rest(rt);
}

/// Where the thumb is; `None`: there is no scrollback.
fn thumb(rt: &Runtime<Host>) -> Option<[f32; 4]> {
    let path = format!("{HISTORY}-scroll-area/scroll-bar/thumb-slot/thumb");
    let mut elements = rt.elements().into_iter();
    let thumb = elements.find(|element| element.path.ends_with(&path))?;
    let [_, _, width, height] = thumb.rect;
    (width > 0. && height > 0.).then_some(thumb.rect)
}

/// How many lines of the scrollback are above the screen, by the bar.
fn above(rt: &Runtime<Host>) -> f32 {
    let (_, y) = rt.scroll_offset_f64(HISTORY).expect("the scrollback");
    y as f32 / cell_size(rt).1
}

/// The number in the first line of the screen.
fn first(rt: &Runtime<Host>) -> usize {
    let screen = screen(rt);
    let line = screen.lines().next().unwrap_or_default();
    let number = line.rsplit(' ').next().unwrap_or_default();
    number.parse().unwrap_or_else(|_| panic!("{line:?}"))
}

/// Drags the middle of the thumb down by so many points.
fn drag_thumb(rt: &mut Runtime<Host>, by: f32) {
    let [x, y, width, height] = thumb(rt).expect("a bar");
    let (x, y) = (x + width / 2., y + height / 2.);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.frame(1. / 60.);
    for step in 1..=4_u8 {
        rt.pointer_move(x, y + by * f32::from(step) / 4.);
        rt.frame(1. / 60.);
    }
    rt.pointer_up(x, y + by);
    rest(rt);
}

/// RUN-1: the bar comes with the first line that left the screen, stands at the right edge, and stays at the end while the
/// program prints: the more lines there are, the shorter it is.
#[test]
fn e18_run1_the_bar_follows_the_output() {
    let project = project();
    let mut rt = started(&project);
    say_lines(&mut rt, 1, 3);
    assert_eq!(thumb(&rt), None, "all the lines are in sight");
    say_lines(&mut rt, 4, 60);
    let place = rect(&rt, HISTORY);
    let bottom = place[1] + place[3];
    let short = thumb(&rt).expect("a bar");
    assert!(
        short[0] > place[0] + place[2] - 20. && short[0] + short[2] <= place[0] + place[2],
        "{short:?} in {place:?}"
    );
    assert!(
        (bottom - short[1] - short[3]).abs() < 4.,
        "{short:?} at {bottom}"
    );
    say_lines(&mut rt, 61, 200);
    let long = thumb(&rt).expect("a bar");
    assert!(
        (bottom - long[1] - long[3]).abs() < 4.,
        "{long:?} at {bottom}"
    );
    assert!(long[3] < short[3] / 2., "{long:?} after {short:?}");
    // The prompt was in the first line of the output, and an empty line is after the last one.
    let lines = (rect(&rt, GRID)[3] / cell_size(&rt).1).round();
    assert!((above(&rt) - (201. - lines)).abs() < 0.1, "{}", above(&rt));
}

/// RUN-1: the thumb takes the screen through the scrollback, and the screen stays where it is in the window; what the
/// program prints meanwhile does not move the lines away; the thumb at the end follows the output again.
#[test]
fn e18_run1_the_thumb_is_dragged() {
    let project = project();
    let mut rt = started(&project);
    say_lines(&mut rt, 1, 200);
    let (grid, end) = (rect(&rt, GRID), thumb(&rt).expect("a bar"));
    drag_thumb(&mut rt, -100.);
    let moved = thumb(&rt).expect("a bar");
    assert!(
        (end[1] - moved[1] - 100.).abs() < 2.,
        "{moved:?} from {end:?}"
    );
    let line = first(&rt);
    assert!((60..150).contains(&line), "{line}");
    assert!(
        (above(&rt) - (line as f32 - 1.)).abs() <= 0.5,
        "{line} at {}",
        above(&rt)
    );
    assert_eq!(rect(&rt, GRID), grid);
    assert_eq!(played().typed(), "", "the program hears nothing of it");

    let lines: String = (201..=300).map(|n| format!("line {n}\r\n")).collect();
    played().say(&lines);
    wait(&mut rt, "the thumb goes up", |rt| {
        thumb(rt).is_some_and(|thumb| thumb[1] < moved[1] - 10.)
    });
    rest(&mut rt);
    assert_eq!(first(&rt), line, "the same lines are in sight");

    drag_thumb(&mut rt, 400.);
    assert!(screen(&rt).contains("line 300"), "{}", screen(&rt));
    say_lines(&mut rt, 301, 302);
    drag_thumb(&mut rt, -1000.);
    assert_eq!(above(&rt), 0.);
    assert!(
        screen(&rt).starts_with("$ line 1\nline 2\n"),
        "{}",
        screen(&rt)
    );
    // The end is the line where the bar was before the drag: it goes there once more.
    focus(&mut rt);
    press(&mut rt, "shift-end");
    rest(&mut rt);
    let (place, thumb) = (rect(&rt, HISTORY), thumb(&rt).expect("a bar"));
    assert!(
        (place[1] + place[3] - thumb[1] - thumb[3]).abs() < 4.,
        "{thumb:?}"
    );
}

/// RUN-1: the bar goes with the keys, the wheel, and what is typed; the keys of the window are not the bar's.
#[test]
fn e18_run1_the_bar_goes_with_the_keys_and_the_wheel() {
    let project = project();
    let mut rt = started(&project);
    say_lines(&mut rt, 1, 200);
    focus(&mut rt);
    let end = above(&rt);
    let go = |rt: &mut Runtime<Host>, keystroke: &str| {
        press(rt, keystroke);
        rest(rt);
        above(rt)
    };
    let lines = (rect(&rt, GRID)[3] / cell_size(&rt).1).round();
    assert!((go(&mut rt, "shift-pageup") - (end - lines)).abs() < 0.1);
    assert_eq!(go(&mut rt, "shift-home"), 0.);
    assert!((go(&mut rt, "shift-end") - end).abs() < 0.1);
    let (x, y) = cell(&rt, 2, 2);
    let height = cell_size(&rt).1;
    rt.wheel_event(WheelEvent::new(0., height * 30.).at(x, y));
    rest(&mut rt);
    assert!((above(&rt) - (end - 30.)).abs() < 0.1, "{}", above(&rt));
    assert_eq!(first(&rt) as f32, (end - 30. + 1.).round());
    let before = rt.state.keys_to_the_window.len();
    assert!((go(&mut rt, "cmd-home") - (end - 30.)).abs() < 0.1);
    assert_eq!(rt.state.keys_to_the_window.len(), before + 1);
    assert!((go(&mut rt, "a") - end).abs() < 0.1, "back to the end");
}

/// RUN-1: a screen reader scrolls it by pages, as the other windows.
#[test]
fn e18_run1_a_screen_reader_scrolls() {
    let project = project();
    let mut rt = started(&project);
    say_lines(&mut rt, 1, 200);
    let end = above(&rt);
    assert!(rt.accessibility_action(HISTORY, Action::ScrollUp, None));
    rest(&mut rt);
    let page = above(&rt);
    assert!(page < end - 5., "{page} of {end}");
    assert!(
        (first(&rt) as f32 - 1. - page).abs() <= 0.5,
        "{}",
        first(&rt)
    );
    rt.accessibility_action(HISTORY, Action::ScrollDown, None);
    rest(&mut rt);
    assert!(screen(&rt).contains("line 200"), "{}", screen(&rt));
}

/// RUN-1: a program with a screen of its own (vim, less) has no scrollback and no bar; after it the bar is at the end.
/// Clear takes the scrollback away, and the bar with it.
#[test]
fn e18_run1_no_bar_without_a_scrollback() {
    let project = project();
    let mut rt = started(&project);
    say_lines(&mut rt, 1, 200);
    let end = above(&rt);
    drag_thumb(&mut rt, -100.);
    played().say("\x1b[?1049h\x1b[Hvim");
    wait(&mut rt, "the second screen", |rt| {
        screen(rt).trim() == "vim"
    });
    rest(&mut rt);
    assert_eq!(thumb(&rt), None);
    played().say("\x1b[?1049l");
    wait_for_screen(&mut rt, "line");
    rest(&mut rt);
    assert!(thumb(&rt).is_some());
    let shown = first(&rt) as f32 - 1.;
    assert!(
        (above(&rt) - shown).abs() < 0.1,
        "{shown} at {} of {end}",
        above(&rt)
    );
    rt.state.execute(CLEAR, Vec::new());
    wait(&mut rt, "nothing to scroll", |rt| thumb(rt).is_none());
}

/// RUN-1: every tab has its own place in its own scrollback.
#[test]
fn e18_run1_each_tab_has_its_place() {
    let project = project();
    let mut rt = started(&project);
    say_lines(&mut rt, 1, 200);
    drag_thumb(&mut rt, -100.);
    let (line, place) = (first(&rt), above(&rt).round());
    rt.state.execute(NEW_TAB, Vec::new());
    wait(&mut rt, "the second shell", |rt| {
        tabs(rt).len() == 2 && screen(rt).trim() == PROMPT.trim_end()
    });
    rest(&mut rt);
    assert_eq!(thumb(&rt), None, "nothing left the screen of the new tab");
    say_lines(&mut rt, 1, 100);
    let second = above(&rt);
    rt.state.execute(PREVIOUS_TAB, Vec::new());
    wait(&mut rt, "the first tab", |rt| {
        screen(rt).starts_with(&format!("line {line}\n"))
    });
    rest(&mut rt);
    assert_eq!(above(&rt).round(), place);
    rt.state.execute(NEXT_TAB, Vec::new());
    wait_for_screen(&mut rt, "line 100");
    rest(&mut rt);
    assert!((above(&rt) - second).abs() < 0.1, "{} {second}", above(&rt));
}

/// RUN-1: the mouse has the lines that are in sight after the bar moved, not the ones that were there.
#[test]
fn e18_run1_the_mouse_selects_what_the_bar_brought() {
    let project = project();
    let mut rt = started(&project);
    say_lines(&mut rt, 1, 200);
    drag_thumb(&mut rt, -100.);
    let line = first(&rt) + 3;
    let ((x0, y), (x1, _)) = (cell(&rt, 3, 0), cell(&rt, 3, 9));
    rt.pointer_down(x0 - 1., y);
    rt.pointer_move(x1, y);
    rt.pointer_up(x1, y);
    rt.frame(1. / 60.);
    rt.state.execute(COPY, Vec::new());
    let copied = format!("line {line}");
    wait(&mut rt, "the selection is copied", |rt| {
        rt.state.clipboard.as_deref().map(str::trim_end) == Some(copied.as_str())
    });
}

/// RUN-1: a full scrollback forgets its first lines while the program prints: the lines in sight stay, and the thumb goes
/// up with them.
#[test]
fn e18_run1_the_bar_goes_after_forgotten_lines() {
    let project = project();
    let mut rt = started(&project);
    say_lines(&mut rt, 1, 10_100);
    drag_thumb(&mut rt, -100.);
    let (line, before) = (first(&rt), above(&rt).round());
    let lines: String = (1..=50).map(|n| format!("more {n}\r\n")).collect();
    played().say(&lines);
    wait(&mut rt, "50 lines are forgotten", |rt| {
        (above(rt).round() - (before - 50.)).abs() < 0.1
    });
    assert_eq!(first(&rt), line);
}

/// The panel gets another height, and the screen has the lines for it: they come from the thread of the model.
fn resize(rt: &mut Runtime<Host>, height: f32) {
    let before = rect(rt, HISTORY)[3];
    rt.set_viewport((900., height), 2.);
    wait(rt, "the lines for the size of the panel", |rt| {
        let (place, line) = (rect(rt, HISTORY)[3], cell_size(rt).1);
        let free = place - rect(rt, GRID)[3];
        place != before && (0. ..line).contains(&free)
    });
    rest(rt);
}

/// RUN-1: a panel that got lower or higher shows the same place: the end stays the end, and after a drag the bar is where
/// the lines in sight are.
#[test]
fn e18_run1_the_bar_and_the_size_of_the_panel() {
    let project = project();
    let mut rt = started(&project);
    say_lines(&mut rt, 1, 200);
    for height in [200., 700., 250., 600., 300., 800.] {
        resize(&mut rt, height);
        assert!(
            screen(&rt).contains("line 200"),
            "{height}: {}",
            screen(&rt)
        );
        let lines = (rect(&rt, GRID)[3] / cell_size(&rt).1).round();
        assert!(
            (above(&rt) - (201. - lines)).abs() < 0.1,
            "{height}: {}",
            above(&rt)
        );
    }
    drag_thumb(&mut rt, -200.);
    resize(&mut rt, 300.);
    let line = first(&rt) as f32;
    assert!(
        (above(&rt) - (line - 1.)).abs() <= 0.5,
        "{line} at {}",
        above(&rt)
    );
}
