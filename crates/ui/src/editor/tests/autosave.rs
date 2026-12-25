//! The documents that are saved by themselves (ED-5, U48, docs/decisions/0193).

use super::*;
use crate::{editor::ask_to_close, shell::places::Focus};

fn project(settings: &str) -> TestProject {
    TestProject::new()
        .file("a.ts", "a\n")
        .file("b.ts", "b\n")
        .settings(&format!("[editor]\n{settings}\n"))
}

fn on_the_disk(project: &TestProject, path: &str) -> String {
    fs::read_to_string(project.root().join(path)).unwrap()
}

/// The threads of the core have the time to write what they were told to.
fn a_while(rt: &mut Runtime<State>) {
    for _ in 0..20 {
        rt.frame(0.);
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}

fn is_modified(rt: &Runtime<State>, path: &str) -> bool {
    rt.state.editor.named(path).expect("open").is_modified()
}

/// U48, UI-167: with `editor.autosave-after` a document is saved so many seconds after its last edit, also one whose tab
/// is not in front any more and without `editor.autosave`; an edit begins the pause anew.
#[test]
fn u48_ui167_a_pause_in_the_typing_saves() {
    let project = project("autosave = false\nautosave-after = 5");
    let mut rt = window(&project);
    open(&mut rt, "a.ts");
    type_text(&mut rt, "1");
    rt.frame(3.);
    type_text(&mut rt, "2");
    rt.frame(3.);
    a_while(&mut rt);
    assert_eq!(on_the_disk(&project, "a.ts"), "a\n", "the pause began anew");
    open(&mut rt, "b.ts");
    type_text(&mut rt, "3");
    rt.frame(2.5);
    wait_until(&mut rt, "a.ts is saved", |s| {
        s.editor.named("a.ts").is_some_and(|tab| !tab.is_modified())
    });
    assert_eq!(on_the_disk(&project, "a.ts"), "12a\n");
    a_while(&mut rt);
    assert!(is_modified(&rt, "b.ts"), "its pause is not over");
    rt.frame(3.);
    wait_until(&mut rt, "b.ts is saved", |s| {
        s.editor.named("b.ts").is_some_and(|tab| !tab.is_modified())
    });
    assert_eq!(on_the_disk(&project, "b.ts"), "3b\n");
}

/// U48, UI-167: a window where nothing moves draws no frames, so the pause asks for the one at its end.
#[test]
fn u48_ui167_the_window_wakes_at_the_end_of_the_pause() {
    let project = project("autosave = false\nautosave-after = 5");
    let mut rt = window(&project);
    open(&mut rt, "a.ts");
    type_text(&mut rt, "1");
    // Nothing blinks without the focus.
    rt.update(|_, tx| tx.blur());
    settle(&mut rt, 60);
    let next = rt.next_wake().map(|wake| wake.as_secs_f64());
    assert!(
        next.is_some_and(|wake| (3.5..=4.0).contains(&wake)),
        "{next:?}"
    );
    rt.frame(next.unwrap_or_default() + 0.01);
    wait_until(&mut rt, "a.ts is saved", |s| {
        s.editor.named("a.ts").is_some_and(|tab| !tab.is_modified())
    });
}

/// U48: a pause saves nothing when the person did not ask for it, and a file that is gone from the disk does not come
/// back by itself.
#[test]
fn u48_a_pause_does_not_save_without_the_setting_nor_a_deleted_file() {
    let without = project("");
    let mut rt = window(&without);
    open(&mut rt, "a.ts");
    type_text(&mut rt, "1");
    rt.frame(1000.);
    a_while(&mut rt);
    assert!(is_modified(&rt, "a.ts"));

    let with = project("autosave-after = 1");
    let mut rt = window(&with);
    open(&mut rt, "a.ts");
    fs::remove_file(with.root().join("a.ts")).unwrap();
    wait_until(&mut rt, "the tab knows", |s| {
        s.editor.front().unwrap().is_deleted()
    });
    type_text(&mut rt, "1");
    rt.frame(10.);
    a_while(&mut rt);
    assert!(!with.root().join("a.ts").exists());
}

/// U48, UI-167: another program and the terminal get the focus: the documents are saved, unless the person turned that off
/// or all of the autosave.
#[test]
fn u48_ui167_another_program_and_the_terminal_save_what_is_open() {
    let to_the_terminal: fn(&mut Runtime<State>) = |rt| {
        let focus = Focus::ToolWindow("terminal.window".into());
        rt.state.shell.places.focus_moved(focus);
    };
    let to_the_project: fn(&mut Runtime<State>) = |rt| {
        let focus = Focus::ToolWindow("project-tree.project".into());
        rt.state.shell.places.focus_moved(focus);
    };
    let to_another_program: fn(&mut Runtime<State>) = |rt| rt.window_focus(false);
    for (settings, goes, saves) in [
        ("", to_another_program, true),
        ("", to_the_terminal, true),
        ("", to_the_project, false),
        ("autosave-on-switch = false", to_another_program, false),
        ("autosave-on-switch = false", to_the_terminal, false),
        ("autosave = false", to_another_program, false),
        ("autosave = false", to_the_terminal, false),
    ] {
        let project = project(settings);
        let mut rt = window(&project);
        open(&mut rt, "a.ts");
        type_text(&mut rt, "1");
        settle(&mut rt, 1);
        goes(&mut rt);
        if saves {
            wait_until(&mut rt, "saved", |s| {
                !s.editor.front().unwrap().is_modified()
            });
        }
        a_while(&mut rt);
        let expected = if saves { "1a\n" } else { "a\n" };
        assert_eq!(on_the_disk(&project, "a.ts"), expected, "{settings}");
    }
}

/// U48: without Also when Switching a tab that is closed is still saved.
#[test]
fn u48_a_closed_tab_is_saved_whatever_the_switch_does() {
    let project = project("autosave-on-switch = false");
    let mut rt = window(&project);
    open(&mut rt, "a.ts");
    type_text(&mut rt, "1");
    settle(&mut rt, 1);
    let id = rt.state.editor.front().unwrap().id;
    rt.update(move |s, _| ask_to_close(&mut s.editor, id));
    wait_until(&mut rt, "the tab closed", |s| s.editor.tabs.is_empty());
    assert_eq!(on_the_disk(&project, "a.ts"), "1a\n");
}

/// A tab with an edit whose file another program changed.
fn in_conflict(project: &TestProject) -> Runtime<State> {
    let mut rt = window(project);
    open(&mut rt, "a.ts");
    type_text(&mut rt, "1");
    fs::write(project.root().join("a.ts"), "theirs\n").unwrap();
    wait_until(&mut rt, "the conflict", |s| {
        s.editor.front().unwrap().conflict.is_some()
    });
    rt
}

/// U48, ED-5: after Keep Mine a text is saved also when it is the one the tab saved before: the disk has another one.
#[test]
fn u48_ed5_keep_mine_writes_a_text_that_was_saved_before() {
    let project = project("autosave = false");
    let mut rt = in_conflict(&project);
    settle(&mut rt, 1);
    run(&rt, "editor.undo", Vec::new());
    wait_until(&mut rt, "the edit is taken back", |s| {
        s.editor.front().unwrap().edit.text == "a\n"
    });
    run(&rt, "editor.keep-changes", Vec::new());
    wait_until(&mut rt, "the person chose", |s| {
        s.editor.front().unwrap().conflict.is_none()
    });
    assert!(is_modified(&rt, "a.ts"), "the disk has another text");
    run(&rt, "editor.save", Vec::new());
    wait_until(&mut rt, "saved", |s| {
        !s.editor.front().unwrap().is_modified()
    });
    assert_eq!(on_the_disk(&project, "a.ts"), "a\n");
}

/// U48, ED-5: the other program takes its change back: there is nothing to choose, and the edits are saved as ever.
#[test]
fn u48_ed5_a_conflict_ends_when_the_disk_is_as_it_was() {
    let project = project("autosave = false");
    let mut rt = in_conflict(&project);
    fs::write(project.root().join("a.ts"), "a\n").unwrap();
    wait_until(&mut rt, "nothing to choose", |s| {
        s.editor.front().unwrap().conflict.is_none()
    });
    assert!(is_modified(&rt, "a.ts"));
    run(&rt, "editor.save", Vec::new());
    wait_until(&mut rt, "saved", |s| {
        !s.editor.front().unwrap().is_modified()
    });
    assert_eq!(on_the_disk(&project, "a.ts"), "1a\n");
}
