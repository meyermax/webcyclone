//! The plugin `project-tree` behind a host that the test plays: what it asks of its window. The window itself is in
//! `tests/tool_windows`.

use std::{cell::RefCell, thread, time::Duration};

use webcyclone_core::{
    Calls, Registry,
    api::{
        commands::Argument,
        project::{ChangeKind, FileChange, ProjectEvent},
        tool_windows::ToolWindowEvent,
    },
    testing::{Pool, TestHost, eventually, wait},
};

const WINDOW: &str = "project-tree.project";
const ROW: &str = "src/a.ts";

/// What the tree selects by itself after Move… of [`ROW`] to `lib`, when the person selects these rows before the project
/// says that the file moved.
fn selected_after(rows: &[&str]) -> Vec<String> {
    let runtime = Pool::new(2);
    let host = TestHost::with_calls(Calls::new(Registry::new(), runtime.clone()), runtime);
    host.register(webcyclone_builtin_project_tree::plugin);
    let element = vec![Argument::new("element", ROW)];
    // The dialog is of the editor, which is not here.
    let _ = wait(
        host.calls
            .run_command("project-tree.move", element)
            .unwrap(),
    );
    for row in rows {
        let event = ToolWindowEvent::Selected((*row).into());
        let told = host.calls.tool_window_event_by_person(WINDOW, event);
        wait(told.unwrap()).unwrap();
    }
    host.take_log();
    let change = |path: &str, kind| FileChange {
        path: path.into(),
        kind,
    };
    host.calls.project_event(ProjectEvent::FilesChanged(vec![
        change(ROW, ChangeKind::Deleted),
        change("lib/a.ts", ChangeKind::Created),
    ]));
    let log = RefCell::new(Vec::new());
    eventually(|| {
        log.borrow_mut().extend(host.take_log());
        log.borrow().contains(&format!("refresh {WINDOW} src"))
    });
    // The selection comes after the rows are asked for again.
    thread::sleep(Duration::from_millis(50));
    let mut log = log.into_inner();
    log.extend(host.take_log());
    let selected = format!("select {WINDOW} ");
    let selected = log.iter().filter_map(|line| line.strip_prefix(&selected));
    selected.map(str::to_owned).collect()
}

/// UI-61, U34: the row of a file that moved is selected where it went, unless the person selected another one meanwhile.
#[test]
fn u34_ui61_a_choice_of_the_person_stays_after_a_move() {
    assert_eq!(selected_after(&[]), ["lib"], "on the way to the file");
    assert_eq!(selected_after(&[ROW]), ["lib"], "the row that moves");
    assert_eq!(selected_after(&["notes.txt"]), [""; 0]);
}
