//! The settings of the behavior of the terminal (U30, UI-154, UI-155, docs/decisions/0190): they work without a restart.

use rune::PointerButton::{Middle, Primary};
use webcyclone_builtin_terminal::{RING_RUN, rang::RANG, views::bell_key};
use webcyclone_core::api::values::Value as CommandValue;

use super::*;

fn with(settings: &str) -> TestProject {
    project().settings(&written(settings))
}

fn written(settings: &str) -> String {
    format!("[terminal]\n{settings}\n")
}

/// Changes the settings of a project that is open and waits until the terminal has them: its shells get a new size with
/// the size of the font.
fn change(rt: &mut Runtime<Host>, project: &TestProject, settings: &str) {
    let columns = || played().running().last().unwrap().1.unwrap().columns;
    let before = columns();
    let size = if before > 150 { 13 } else { 8 };
    let settings = written(&format!("font-size = {size}\n{settings}"));
    std::fs::write(project.paths().settings(), settings).unwrap();
    wait(rt, "the settings", |_| columns() != before);
}

/// The frames in which something that must not happen would have happened.
fn a_while(rt: &mut Runtime<Host>) {
    for _ in 0..20 {
        rt.frame(1. / 60.);
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn press_with(rt: &mut Runtime<Host>, button: rune::PointerButton, (x, y): (f32, f32)) {
    rt.button_down(x, y, button);
    rt.frame(1. / 60.);
    rt.button_up(x, y, button);
    rt.frame(1. / 60.);
}

/// Selects the cells of a line with the mouse.
fn select(rt: &mut Runtime<Host>, line: usize, from: usize, to: usize) {
    let (from, to) = (cell(rt, line, from), cell(rt, line, to));
    rt.button_down(from.0 - 3., from.1, Primary);
    rt.pointer_move(to.0 + 3., to.1);
    rt.button_up(to.0 + 3., to.1, Primary);
    rt.frame(1. / 60.);
}

/// UI-154: the directory, the variables and the name of a new tab.
#[test]
fn u30_ui154_a_tab_starts_as_the_settings_say() {
    let project =
        with("start-directory = \"src\"\nenvironment = [\"A=1\", \"GIT_DIR\"]\ntab-name = \"zsh\"");
    let mut rt = open(&project);
    rt.state.execute(NEW_TAB, Vec::new());
    wait(&mut rt, "two shells", |_| played().running().len() == 2);
    assert_eq!(tabs(&rt), ["zsh", "zsh (2)*"]);
    for (command, _) in played().running() {
        assert_eq!(command.directory.as_deref(), Some("src"));
        let environment = command.environment.iter();
        let environment = environment.map(|it| (it.name.as_str(), it.value.as_deref()));
        assert_eq!(
            environment.collect::<Vec<_>>(),
            [("A", Some("1")), ("GIT_DIR", None)]
        );
    }
}

/// UI-154: what is selected with the mouse goes to the clipboard at once, if the setting says so; a click selects
/// nothing and copies nothing.
#[test]
fn u30_ui154_a_selection_is_copied() {
    let project = with("");
    let mut rt = open(&project);
    played().say("\r\nfirst second\r\n");
    wait_for_screen(&mut rt, "first second");
    select(&mut rt, 1, 0, 4);
    a_while(&mut rt);
    assert_eq!(rt.state.clipboard, None, "off at first");
    change(&mut rt, &project, "copy-on-selection = true");
    wait_for_screen(&mut rt, "first second");
    select(&mut rt, 1, 6, 11);
    wait(&mut rt, "the text is copied", |rt| {
        rt.state.clipboard.as_deref() == Some("second")
    });
    let place = cell(&rt, 1, 2);
    press_with(&mut rt, Primary, place);
    a_while(&mut rt);
    assert_eq!(rt.state.clipboard.as_deref(), Some("second"));
}

/// UI-154: the middle button pastes unless the setting says no; a program that has the mouse gets the button instead,
/// unless the setting keeps the mouse for the terminal.
#[test]
fn u30_ui154_the_middle_button_and_the_mouse_of_a_program() {
    let project = with("");
    let mut rt = open(&project);
    rt.state.clipboard = Some("pasted".into());
    let place = cell(&rt, 0, 3);
    press_with(&mut rt, Middle, place);
    wait_for_typed(&mut rt, "pasted");

    played().say("\x1b[?1000h\x1b[?1006hasked\r\n");
    wait_for_screen(&mut rt, "asked");
    let before = played().typed();
    press_with(&mut rt, Middle, place);
    a_while(&mut rt);
    let typed = played().typed();
    assert_eq!(&typed[before.len()..], "\x1b[<1;4;1M\x1b[<1;4;1m");

    change(&mut rt, &project, "mouse-reporting = false");
    let before = played().typed();
    let place = cell(&rt, 0, 3);
    press_with(&mut rt, Middle, place);
    wait_for_typed(&mut rt, "pasted");
    rt.wheel_event(WheelEvent::new(0., 100.).at(place.0, place.1));
    a_while(&mut rt);
    assert_eq!(&played().typed()[before.len()..], "pasted");

    change(
        &mut rt,
        &project,
        "mouse-reporting = false\npaste-on-middle-click = false",
    );
    let before = played().typed();
    press_with(&mut rt, Middle, place);
    a_while(&mut rt);
    assert_eq!(played().typed(), before);
}

/// UI-154: the tab whose program rang the bell has a mark until a person looks at it; the tab in front of the person has
/// none, and nobody has one without the setting.
#[test]
fn u30_ui154_the_bell_marks_a_tab() {
    let project = with("");
    let mut rt = open(&project);
    focus(&mut rt);
    played().say("\x07heard\r\n");
    wait_for_screen(&mut rt, "heard");
    assert_eq!(tabs(&rt), ["Local*"], "the person sees it");

    rt.state.execute(NEW_TAB, Vec::new());
    wait(&mut rt, "two shells", |_| played().running().len() == 2);
    wait_for_screen(&mut rt, PROMPT.trim_end());
    rt.state.execute(PREVIOUS_TAB, Vec::new());
    wait(&mut rt, "the first tab", |rt| tabs(rt)[0] == "Local*");
    played().say("\x07");
    wait(&mut rt, "the mark", |rt| {
        tabs(rt) == ["Local*", "Local (2), the bell rang"]
    });
    assert!(rt.find(&bell_key(1)).is_some());
    assert!(rt.find(&bell_key(0)).is_none());
    rt.state.execute(NEXT_TAB, Vec::new());
    wait(&mut rt, "it is seen", |rt| {
        tabs(rt) == ["Local", "Local (2)*"]
    });
    assert!(rt.find(&bell_key(1)).is_none());

    change(&mut rt, &project, "bell = false");
    rt.state.execute(PREVIOUS_TAB, Vec::new());
    wait(&mut rt, "the first tab", |rt| tabs(rt)[0] == "Local*");
    // The title comes after the bell.
    played().say("\x07\x1b]0;rang\x07");
    wait(&mut rt, "the title", |rt| tabs(rt) == ["Local*", "rang"]);
}

/// U40, UI-88: a program that rings while no window is in front is heard at once, by the name WebCyclone gave the tab and
/// not by the title the program gave itself, once of many bells; not at a window in front, and not without the setting.
#[test]
fn u40_the_bell_is_heard_when_no_window_is_in_front() {
    let project = with("");
    let mut rt = open(&project);
    let heard = |rt: &Runtime<Host>| {
        let past = rt.state.project.services.notifications.past("en");
        let bells = past.into_iter().map(|past| past.notification);
        let bells = bells.filter(|shown| shown.id == RANG);
        bells.map(|shown| shown.text).collect::<Vec<_>>()
    };
    // One bell of a second is heard.
    let later = || std::thread::sleep(Duration::from_millis(1_100));
    played().say("\x07first\r\n");
    wait_for_screen(&mut rt, "first");
    assert!(heard(&rt).is_empty(), "the window is in front");

    rt.state.project.signals.set_in_front(false);
    later();
    played().say("\x1b]0;a secret\x07\x07\x07second\r\n");
    wait_for_screen(&mut rt, "second");
    assert_eq!(heard(&rt), ["Local in the terminal asks for you"]);

    change(&mut rt, &project, "bell = false");
    later();
    played().say("\x07third\r\n");
    wait_for_screen(&mut rt, "third");
    assert_eq!(heard(&rt).len(), 1);
}

/// L38, U40: a plugin that hears that the program of its run asks for the person rings for it: the tab has the mark, and with
/// no window in front the system says it, by the name the plugin gave; not without the setting.
#[test]
fn l38_u40_a_plugin_rings_for_its_run() {
    SEEN.lock().unwrap().clear();
    let project = with("");
    let mut rt = open(&project);
    rt.state.execute("runner.build", Vec::new());
    wait(&mut rt, "the run", |rt| {
        SEEN.lock().unwrap().len() == 1 && tabs(rt) == ["Local", "build*"]
    });
    let run = SEEN.lock().unwrap()[0].clone();
    let run: i64 = run.strip_prefix("run ").unwrap().parse().unwrap();
    rt.state.execute(PREVIOUS_TAB, Vec::new());
    wait(&mut rt, "the shell", |rt| tabs(rt) == ["Local*", "build"]);
    let rings = |rt: &mut Runtime<Host>| {
        let arguments = vec![
            Argument::new("run", CommandValue::Integer(run)),
            Argument::new("text", "Claude Code".to_owned()),
        ];
        rt.state.execute(RING_RUN, arguments);
    };
    let heard = |rt: &Runtime<Host>| {
        let past = rt.state.project.services.notifications.past("en");
        let bells = past.into_iter().map(|past| past.notification);
        let bells = bells.filter(|shown| shown.id == RANG);
        bells.map(|shown| shown.text).collect::<Vec<_>>()
    };
    rings(&mut rt);
    wait(&mut rt, "the mark", |rt| {
        tabs(rt) == ["Local*", "build, the bell rang"]
    });
    assert!(heard(&rt).is_empty(), "the window is in front");
    rt.state.project.signals.set_in_front(false);
    rings(&mut rt);
    let words = ["Claude Code in the terminal asks for you"];
    wait(&mut rt, "the system", |rt| heard(rt) == words);

    rt.state.execute(NEXT_TAB, Vec::new());
    wait(&mut rt, "it is seen", |rt| tabs(rt) == ["Local", "build*"]);
    rt.state.execute(PREVIOUS_TAB, Vec::new());
    change(&mut rt, &project, "bell = false");
    rings(&mut rt);
    a_while(&mut rt);
    assert_eq!(tabs(&rt), ["Local*", "build"]);
    assert_eq!(heard(&rt).len(), 1);
}

/// UI-154: with the setting the tab of a shell that ended closes, the last one with its window; a program of another
/// plugin keeps its tab, and so does a shell that could not start.
#[test]
fn u30_ui154_an_ended_shell_closes_its_tab() {
    let project = with("close-on-exit = true");
    let mut rt = open(&project);
    focus(&mut rt);
    rt.state.execute("runner.build", Vec::new());
    wait(&mut rt, "the run", |rt| tabs(rt) == ["Local", "build*"]);
    played().exit(Some(0));
    wait(&mut rt, "the end of the run", |rt| status(rt).is_some());
    a_while(&mut rt);
    assert_eq!(tabs(&rt), ["Local", "build*"]);
    rt.state.execute(CLOSE_TAB, Vec::new());
    wait(&mut rt, "one tab", |rt| tabs(rt) == ["Local*"]);

    rt.state.execute(NEW_TAB, Vec::new());
    wait(&mut rt, "two shells", |_| played().running().len() == 2);
    played().exit(Some(3));
    wait(&mut rt, "the tab closes", |rt| tabs(rt) == ["Local*"]);
    // The run of the other plugin showed the window.
    let is_hidden = |rt: &Runtime<Host>| {
        let mut moves = rt.state.moves.iter();
        moves.any(|moved| matches!(moved, Move::Toggle { window, .. } if window == WINDOW))
    };
    assert!(!is_hidden(&rt));
    played().exit(Some(0));
    wait(&mut rt, "the window hides", |rt| is_hidden(rt));
    assert!(tabs(&rt).is_empty());
}

/// UI-154: without the focus the window could only show itself, so its last tab stays.
#[test]
fn u30_ui154_the_last_tab_stays_without_the_focus() {
    let project = with("close-on-exit = true");
    let mut rt = open(&project);
    played().exit(Some(0));
    wait(&mut rt, "the end", |rt| status(rt).is_some());
    a_while(&mut rt);
    assert_eq!(tabs(&rt), ["Local*"]);
    assert!(rt.state.moves.is_empty());
}

/// UI-154, UI-155: the cursor of the settings, in the tabs that are open too, until a program chooses its own; the
/// lines above the screen are as many as the settings say.
#[test]
fn u30_ui155_the_cursor_and_the_scrollback() {
    let project = with("cursor-shape = \"beam\"\nscrollback = 30");
    let mut rt = open(&project);
    focus(&mut rt);
    let width = |rt: &Runtime<Host>| {
        rt.find("terminal-cursor")
            .map(|_| rect(rt, "terminal-cursor")[2].round())
    };
    wait(&mut rt, "the vertical line", |rt| width(rt) == Some(2.));
    let lines: String = (1..=100).map(|line| format!("line {line}\r\n")).collect();
    played().say(&lines);
    wait_for_screen(&mut rt, "line 100");
    let first = |rt: &mut Runtime<Host>| {
        for _ in 0..12 {
            press(rt, "shift-pageup");
        }
        a_while(rt);
        let screen = screen(rt);
        let first = screen.lines().next().unwrap_or_default();
        first.trim_start_matches("line ").parse::<i32>().unwrap()
    };
    let rows = i32::from(played().running().last().unwrap().1.unwrap().rows);
    // The last row is the one of the cursor.
    assert_eq!(first(&mut rt), 100 - (rows - 1) - 30 + 1);

    change(
        &mut rt,
        &project,
        "cursor-shape = \"underline\"\nscrollback = 5",
    );
    let cell = cell_size(&rt).0.round();
    wait(&mut rt, "the underline", |rt| width(rt) == Some(cell));
    // The screen of the smaller font took what was above it: more lines go there.
    let lines: String = (101..=200).map(|line| format!("line {line}\r\n")).collect();
    played().say(&lines);
    wait_for_screen(&mut rt, "line 200");
    let rows = i32::from(played().running().last().unwrap().1.unwrap().rows);
    assert_eq!(first(&mut rt), 200 - (rows - 1) - 5 + 1);
    press(&mut rt, "shift-end");
    // DECSCUSR: a steady vertical line, and the cursor of the settings again.
    played().say("\x1b[6 q");
    wait(&mut rt, "the one of the program", |rt| {
        width(rt) == Some(2.)
    });
    played().say("\x1b[0 q");
    wait(&mut rt, "the one of the settings", |rt| {
        width(rt) == Some(cell)
    });
}
