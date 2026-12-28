//! The window Run (R5, RN-28, RN-29, docs/decisions/0201) in the whole window of the program: what a person runs has tabs there,
//! and the shells are played.

use webcyclone_builtin_terminal::{
    CLOSE_OTHERS, PIN, RUN_WINDOW, TOGGLE_RUN,
    views::{OF_THE_RUNS, RERUN_BUTTON, STOP_BUTTON, in_editor_tab},
};
use webcyclone_ui::{
    State,
    editor::services::{plugin as services, rows::Row},
    shell::places::Focus,
    testing::{element_text, open_file, press_keys, settle},
    tool_windows::{action_key, menu_item_key, row_key},
};

use super::{
    editor_tab::{execute, has_the_keys, until, window},
    *,
};

fn of_the_runs(key: &str) -> String {
    in_editor_tab(key, OF_THE_RUNS)
}

fn runs(rt: &Runtime<State>) -> Vec<String> {
    match rt.find(&of_the_runs("terminal-tabs")) {
        Some(_) => tabs_in(rt, &of_the_runs("terminal-tabs")),
        None => Vec::new(),
    }
}

fn until_runs(rt: &mut Runtime<State>, expected: &[&str], programs: usize) {
    until(rt, &format!("{expected:?}"), |rt| {
        runs(rt) == expected && played().running().len() == programs
    });
    settle(rt, 2);
}

fn press(rt: &mut Runtime<State>, key: &str) {
    webcyclone_ui::testing::click(rt, key);
    settle(rt, 2);
}

/// The person goes to the file, which is in front already: what starts now starts from the editor only when it has the keys.
fn to_the_editor(rt: &mut Runtime<State>, path: &str) {
    open_file(rt, path);
    until(rt, "the editor with the keys", |rt| {
        *rt.state.shell.places.focus() == Focus::Editors
    });
}

fn is_shown(rt: &Runtime<State>, window: &str) -> bool {
    rt.state.shell.shown.iter().any(|id| id == window)
}

/// RN-36: what starts in Services leaves its tree in sight, which says how it goes, also the first time, when the window Run has
/// not been there yet; Enter shows the output. A run that starts from elsewhere brings the window Run.
#[test]
fn r20_rn36_a_start_in_services_leaves_the_tree_in_sight() {
    let run = "kind = \"command\"\ncommand = \"serve\"\n";
    let project = project().file("main.js", "1;\n").file(
        ".webcyclone/runs/api.toml",
        &format!("name = \"api\"\n{run}"),
    );
    let mut rt = window(&project);
    let shells = played().running().len();
    open_file(&mut rt, "main.js");
    execute(&rt, services::TOGGLE_WINDOW, Vec::new());
    let row = row_key(services::WINDOW, &Row::Run("api".into()).id());
    until(&mut rt, "the run in Services", |rt| rt.find(&row).is_some());
    settle(&mut rt, 5);
    press(&mut rt, &row);
    press(&mut rt, &action_key(services::WINDOW, services::START));
    until(&mut rt, "the program", |rt| {
        let says = element_text(rt, &row).unwrap_or_default();
        played().running().len() == shells + 1 && says.contains("running")
    });
    settle(&mut rt, 30);
    assert!(
        is_shown(&rt, services::WINDOW),
        "{:?}",
        rt.state.shell.shown
    );
    assert!(!is_shown(&rt, RUN_WINDOW), "{:?}", rt.state.shell.shown);
    assert!(rt.state.shell.places.has_focus(services::WINDOW));

    press_keys(&mut rt, "enter");
    until_runs(&mut rt, &["api*"], shells + 1);
    assert!(is_shown(&rt, RUN_WINDOW));
    to_the_editor(&mut rt, "main.js");
    execute(&rt, services::TOGGLE_WINDOW, Vec::new());
    until(&mut rt, "Services again", |rt| rt.find(&row).is_some());
    played().exit(Some(3));
    until(&mut rt, "the end of the program", |rt| {
        let says = element_text(rt, &row).unwrap_or_default();
        says.contains("failed with code 3")
    });

    // From the menu of the row, which has the focus while it is open.
    let (x, y) = rt.find(&row).expect("the row");
    rt.secondary_down(x, y);
    rt.secondary_up(x, y);
    let item = menu_item_key(services::WINDOW, services::START);
    until(&mut rt, "the menu", |rt| rt.find(&item).is_some());
    settle(&mut rt, 30);
    press(&mut rt, &item);
    until(&mut rt, "the program again", |rt| {
        let says = element_text(rt, &row).unwrap_or_default();
        played().running().len() == shells + 1 && says.contains("running")
    });
    settle(&mut rt, 30);
    assert!(
        is_shown(&rt, services::WINDOW),
        "{:?}",
        rt.state.shell.shown
    );

    // From the editor.
    to_the_editor(&mut rt, "main.js");
    execute(&rt, "runs.run", Vec::new());
    until(&mut rt, "the window Run", |rt| is_shown(rt, RUN_WINDOW));
}

/// RN-28, RN-29: a run has a tab in the window Run and none in Terminal; Rerun takes the same tab when the program is over,
/// and a new one beside a pinned tab; the first Stop is Ctrl+C, the second one ends the program; Close Other Tabs leaves
/// the pinned one; the window hides and comes with its keys.
#[test]
fn r5_rn28_rn29_the_window_run() {
    let project = project().file("main.js", "1;\n");
    let mut rt = window(&project);
    let shells = played().running().len();
    open_file(&mut rt, "main.js");
    execute(&rt, "runs.run", Vec::new());
    until_runs(&mut rt, &["main.js*"], shells + 1);
    assert!(rt.state.shell.shown.iter().any(|id| id == RUN_WINDOW));
    let (command, _) = played().running().pop().unwrap();
    let is_marked = command
        .environment
        .iter()
        .any(|variable| variable.name == webcyclone_view_api::OF_A_RUN);
    assert!(!is_marked, "the mark is not for the program");

    played().exit(Some(3));
    let status = of_the_runs("terminal-status");
    until(&mut rt, "the code of the program", |rt| {
        webcyclone_ui::testing::element_text(rt, &status).is_some_and(|text| text.contains('3'))
    });
    press(&mut rt, RERUN_BUTTON);
    until_runs(&mut rt, &["main.js*"], shells + 1);

    press(&mut rt, &of_the_runs(SCREEN));
    has_the_keys(&mut rt, &of_the_runs(SCREEN));
    execute(&rt, PIN, Vec::new());
    settle(&mut rt, 5);
    played().exit(Some(0));
    until(&mut rt, "the end", |_| played().running().len() == shells);
    settle(&mut rt, 5);
    press_keys(&mut rt, if MACOS { "cmd-r" } else { "ctrl-f5" });
    until_runs(&mut rt, &["main.js", "main.js*"], shells + 1);

    press(&mut rt, STOP_BUTTON);
    until(&mut rt, "Ctrl+C", |_| played().typed().ends_with('\u{3}'));
    assert_eq!(played().running().len(), shells + 1);
    press(&mut rt, STOP_BUTTON);
    until(&mut rt, "the end of the program", |_| {
        played().running().len() == shells
    });
    settle(&mut rt, 5);
    execute(&rt, "runs.run", Vec::new());
    until_runs(&mut rt, &["main.js", "main.js*"], shells + 1);
    played().exit(Some(0));
    settle(&mut rt, 5);
    press(&mut rt, &of_the_runs(SCREEN));
    execute(&rt, CLOSE_OTHERS, Vec::new());
    settle(&mut rt, 5);
    assert_eq!(runs(&rt).len(), 2, "the other one is pinned");
    execute(&rt, TOGGLE_RUN, Vec::new());
    until(&mut rt, "the window is hidden", |rt| {
        !rt.state.shell.shown.iter().any(|id| id == RUN_WINDOW)
    });
    // Both windows are at the bottom, one at a time.
    execute(&rt, TOGGLE, Vec::new());
    until(&mut rt, "the window Terminal", |rt| {
        rt.find("terminal-tabs").is_some()
    });
    assert_eq!(tabs(&rt).len(), 1, "the shell alone");
}

/// R6, RN-31: without the wraps a program of the window Run has a wide terminal, which the window scrolls to the side; the shells
/// of the window Terminal keep their width, and the setting works at once.
#[test]
fn r6_rn31_the_lines_are_not_wrapped() {
    let project = project().file("main.js", "1;\n");
    let mut rt = window(&project);
    let shells = played().running().len();
    open_file(&mut rt, "main.js");
    execute(&rt, "runs.run", Vec::new());
    until_runs(&mut rt, &["main.js*"], shells + 1);
    let columns = || -> Vec<u16> {
        let sizes = played().running().into_iter().filter_map(|(_, size)| size);
        sizes.map(|size| size.columns).collect()
    };
    let lines = of_the_runs("terminal-lines");
    let width = |rt: &Runtime<State>| webcyclone_ui::testing::element(rt, &lines).rect[2];
    let room = width(&rt);
    assert!(columns().iter().all(|columns| *columns < 400));

    let write = |wraps: bool| {
        let text = format!("[terminal]\nrun-soft-wrap = {wraps}\n");
        std::fs::write(project.paths().settings(), text).unwrap();
    };
    write(false);
    until(&mut rt, "a wide terminal", |_| columns().contains(&400));
    let wide = columns().into_iter().filter(|columns| *columns == 400);
    assert_eq!(wide.count(), 1, "the shell keeps its width");
    settle(&mut rt, 2);
    assert!(width(&rt) > room * 2., "{} of {room}", width(&rt));
    let long = "x".repeat(300);
    played().say(&format!("{long}\r\nnext\r\n"));
    until(&mut rt, "the output", |rt| {
        screen_of(rt, &of_the_runs(SCREEN)).contains("next")
    });
    let shown = screen_of(&rt, &of_the_runs(SCREEN));
    // The played program begins with `$ `, as every shell of these tests.
    assert_eq!(shown, format!("$ {long}\nnext"), "a line in one");

    write(true);
    until(&mut rt, "the width of the window", |_| {
        !columns().contains(&400)
    });
    settle(&mut rt, 2);
    assert_eq!(width(&rt), room);
}
