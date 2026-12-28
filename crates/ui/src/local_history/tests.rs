//! Local History in the window (U18, UI-159, docs/decisions/0193). The tests do not wait for the watcher of the disk: they
//! ask the history to look.

use std::fs;

use futures_lite::future::block_on;
use rune::Runtime;
use webcyclone_core::{SettingsLayer, writes};

use super::*;
use crate::{
    palettes::Kind,
    testing::{
        TestProject, click, headless, open_file, press_keys, select, settle, type_text, until_open,
        wait_until,
    },
    tool_windows::row_key,
    window::State,
};

/// The window of a project whose history has begun.
fn window(project: &TestProject) -> Runtime<State> {
    let mut startup = project.startup();
    // It may tell of the first of several files before the last one is written: then one change is two.
    startup.watch_the_disk = false;
    let mut rt = headless(State::opening(startup, None), false);
    until_open(&mut rt);
    settle(&mut rt, 2);
    let (history, wanted) = {
        let project = rt.state.project.as_ref().unwrap();
        (project.local_history.clone(), wanted(&project.settings))
    };
    let on = Wanted {
        is_on: true,
        ..wanted
    };
    block_on(history.want(on));
    block_on(history.look());
    assert_eq!(history.condition(), Condition::Ready);
    rt
}

fn history(rt: &Runtime<State>) -> LocalHistory {
    rt.state.project.as_ref().unwrap().local_history.clone()
}

fn run(rt: &mut Runtime<State>, command: &str, args: &[(&str, &str)]) {
    let args = args.iter();
    let args = args.map(|(name, value)| Argument::new(*name, *value));
    let runner = &rt.state.project.as_ref().expect("a project").runner;
    runner
        .execute_by_person(command.into(), args.collect())
        .unwrap_or_else(|error| panic!("{command}: {error}"));
    settle(rt, 2);
}

/// A message to the agent. The command does its work on another thread: what is written after this is of the turn.
fn begin(rt: &mut Runtime<State>, words: &str) {
    let number = |history: &LocalHistory| history.last_turn().map(|turn| turn.number);
    let before = number(&history(rt));
    run(rt, BEGIN_TURN, &[(TEXT, words)]);
    wait_until(rt, "the turn begins", |s| {
        number(&s.project.as_ref().unwrap().local_history) != before
    });
}

/// Another program writes a file (`None`: deletes it), and the history sees it.
fn write(rt: &mut Runtime<State>, project: &TestProject, path: &str, text: Option<&str>) {
    let file = project.root().join(path);
    match text {
        Some(text) => {
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(file, text).unwrap();
        }
        None => fs::remove_file(file).unwrap(),
    }
    block_on(history(rt).look());
    settle(rt, 2);
}

fn on_the_disk(project: &TestProject, path: &str) -> Option<String> {
    fs::read_to_string(project.root().join(path)).ok()
}

/// The labels of the rows under the one that says whose history it is.
fn rows(s: &State) -> Vec<String> {
    let rows = s.tool_windows.rows(WINDOW).into_iter().skip(1);
    rows.map(|row| row.trim().to_owned()).collect()
}

/// The muted words beside the labels, from the top.
fn details_of(rt: &Runtime<State>) -> Vec<String> {
    let start = row_key(WINDOW, "");
    let elements = rt.elements().into_iter().filter(|element| !element.exiting);
    let details = elements.filter_map(|element| {
        let key = element.key?;
        let is_detail = key.starts_with(&start) && key.ends_with("/detail");
        Some((element.rect[1], element.text.filter(|_| is_detail)?))
    });
    let mut details: Vec<(f32, String)> = details.collect();
    details.sort_by(|(one, _), (other, _)| one.total_cmp(other));
    details.into_iter().map(|(_, detail)| detail).collect()
}

/// The words are what is drawn, so a frame is needed for each look.
#[track_caller]
fn until_the_first_detail(rt: &mut Runtime<State>, wanted: &str) {
    let began = std::time::Instant::now();
    while details_of(rt).first().is_none_or(|first| first != wanted) {
        let said = details_of(rt);
        assert!(began.elapsed().as_secs() < 20, "no {wanted}: {said:?}");
        std::thread::sleep(std::time::Duration::from_millis(5));
        settle(rt, 1);
    }
}

#[track_caller]
fn until_rows(rt: &mut Runtime<State>, count: usize) {
    wait_until(rt, &format!("{count} rows"), |s| rows(s).len() == count);
    settle(rt, 2);
}

fn number(rt: &Runtime<State>, back: usize) -> u64 {
    let records = history(rt).records();
    records[records.len() - 1 - back].number
}

fn row(node: Node) -> String {
    node.id()
}

fn until_asked(rt: &mut Runtime<State>) -> String {
    wait_until(rt, "the question", |s| {
        let open = s.palettes.open.as_ref();
        open.is_some_and(|open| open.kind == Kind::Confirm)
    });
    settle(rt, 30);
    let open = rt.state.palettes.open.as_ref().unwrap();
    open.note.clone().unwrap_or_default()
}

/// The button of the question; Cancel is above it.
fn agree(rt: &mut Runtime<State>) {
    press_keys(rt, "down");
    press_keys(rt, "enter");
    settle(rt, 2);
}

/// UI-159: Show History of a file: its states, the last one first; Revert to This State gives the text back, one step of
/// undo in the open document, and saves it. The revert itself is a change that can be reverted.
#[test]
fn u18_ui159_a_file_gets_an_old_state_back() {
    let project = TestProject::new().file("src/a.ts", "one\nsame\n");
    let mut rt = window(&project);
    write(&mut rt, &project, "src/a.ts", Some("two\nsame\n"));
    write(&mut rt, &project, "src/a.ts", Some("three\nsame\n"));
    open_file(&mut rt, "src/a.ts");
    run(&mut rt, SHOW, &[]);
    until_rows(&mut rt, 3);
    let first = rt.state.tool_windows.rows(WINDOW)[0].clone();
    assert!(first.contains("a.ts"), "{first}");

    let two = row(Node::State(number(&rt, 1)));
    run(&mut rt, REVERT, &[(ELEMENT, &two)]);
    wait_until(&mut rt, "the text of the second state", |s| {
        s.editor
            .front()
            .is_some_and(|tab| tab.edit.text == "two\nsame\n")
    });
    wait_until(&mut rt, "it is saved", |_| {
        on_the_disk(&project, "src/a.ts").as_deref() == Some("two\nsame\n")
    });
    block_on(history(&rt).look());
    until_rows(&mut rt, 4);
    // Undo is about the text once the focus is in it.
    press_keys(&mut rt, "escape");
    run(&mut rt, "editor.undo", &[]);
    assert_eq!(rt.state.editor.front().unwrap().edit.text, "three\nsame\n");

    // As it was when the history began, by the selected row.
    click(&mut rt, &row_key(WINDOW, &Node::First.id()));
    run(&mut rt, REVERT, &[]);
    wait_until(&mut rt, "the first text", |_| {
        on_the_disk(&project, "src/a.ts").as_deref() == Some("one\nsame\n")
    });
}

/// UI-159, the case it is for: an agent deleted a file and spoiled another one. Undo This Change of the project gives both
/// back after a question; the file that was changed since stays.
#[test]
fn u18_ui159_a_change_of_several_files_is_undone() {
    let trash = tempfile::tempdir().unwrap();
    let trashed = writes::trash_into(trash.path());
    let project = TestProject::new()
        .file("a.ts", "a")
        .file("src/b.ts", "b")
        .file("c.ts", "c");
    let mut rt = window(&project);
    fs::write(project.root().join("a.ts"), "spoiled").unwrap();
    fs::write(project.root().join("c.ts"), "spoiled too").unwrap();
    fs::write(project.root().join("new.ts"), "new").unwrap();
    write(&mut rt, &project, "src/b.ts", None);
    let change = row(Node::Record(number(&rt, 0)));
    write(&mut rt, &project, "c.ts", Some("mine since"));
    run(&mut rt, SHOW_PROJECT, &[]);
    until_rows(&mut rt, 2);
    run(&mut rt, UNDO, &[(ELEMENT, &change)]);
    let question = until_asked(&mut rt);
    assert!(
        question.starts_with("3 files change, 1 of them go to the Trash. 1 stay"),
        "{question}"
    );
    assert_eq!(on_the_disk(&project, "a.ts").as_deref(), Some("spoiled"));
    agree(&mut rt);
    wait_until(&mut rt, "the files are back", |_| {
        on_the_disk(&project, "a.ts").as_deref() == Some("a")
            && on_the_disk(&project, "src/b.ts").as_deref() == Some("b")
            && on_the_disk(&project, "new.ts").is_none()
    });
    assert_eq!(on_the_disk(&project, "c.ts").as_deref(), Some("mine since"));
    assert_eq!(trashed.trashed().len(), 1);
}

/// UI-159: a directory gets the state it had at a label; a file that came since goes to the Trash.
#[test]
fn u18_ui159_a_directory_gets_the_state_of_a_label_back() {
    let trash = tempfile::tempdir().unwrap();
    let _trashed = writes::trash_into(trash.path());
    let project = TestProject::new()
        .file("src/a.ts", "a")
        .file("other.ts", "other");
    let mut rt = window(&project);
    run(&mut rt, PUT_LABEL, &[]);
    wait_until(&mut rt, "the prompt", |s| s.palettes.open.is_some());
    settle(&mut rt, 2);
    type_text(&mut rt, "before the agent");
    press_keys(&mut rt, "enter");
    wait_until(&mut rt, "the label", |s| {
        let project = s.project.as_ref().unwrap();
        project.local_history.records().len() == 1
    });
    let label = row(Node::Label(number(&rt, 0)));
    write(&mut rt, &project, "src/a.ts", Some("changed"));
    write(&mut rt, &project, "src/new.ts", Some("new"));
    write(&mut rt, &project, "other.ts", Some("changed"));
    run(&mut rt, SHOW, &[(ELEMENT, "src")]);
    until_rows(&mut rt, 3);
    // The last one first; the change of `other.ts` is not of the directory.
    let details = [
        "new.ts".to_owned(),
        "a.ts".to_owned(),
        "before the agent".to_owned(),
    ];
    assert_eq!(details_of(&rt), details);
    run(&mut rt, REVERT, &[(ELEMENT, &label)]);
    until_asked(&mut rt);
    agree(&mut rt);
    wait_until(&mut rt, "the directory is as it was", |_| {
        on_the_disk(&project, "src/a.ts").as_deref() == Some("a")
            && on_the_disk(&project, "src/new.ts").is_none()
    });
    assert_eq!(
        on_the_disk(&project, "other.ts").as_deref(),
        Some("changed")
    );
}

/// L37, LG-142: what changed since the last message to an agent is one list, each file against what it was; the person takes
/// back one of them or all; a file that came since goes to the Trash, one that got another name gets the old one back.
#[test]
fn l37_lg142_the_last_turn_of_an_agent() {
    let trash = tempfile::tempdir().unwrap();
    let _trashed = writes::trash_into(trash.path());
    let project = TestProject::new()
        .file("a.ts", "a")
        .file("b.ts", "b")
        .file("old.ts", "old");
    let mut rt = window(&project);
    run(&mut rt, SHOW_TURN, &[]);
    wait_until(&mut rt, "there was no message yet", |s| {
        !s.shell.cards.notifications.is_empty()
    });
    assert_eq!(rows(&rt.state).len(), 0);
    write(&mut rt, &project, "a.ts", Some("mine"));
    begin(&mut rt, "\n Fix the sum\nand the tests");
    write(&mut rt, &project, "a.ts", Some("first"));
    write(&mut rt, &project, "a.ts", Some("second"));
    write(&mut rt, &project, "b.ts", Some("changed"));
    write(&mut rt, &project, "b.ts", Some("b"));
    write(&mut rt, &project, "new.ts", Some("new"));
    fs::rename(
        project.root().join("old.ts"),
        project.root().join("other.ts"),
    )
    .unwrap();
    run(&mut rt, SHOW_TURN, &[]);
    until_rows(&mut rt, 3);
    let details = [
        "To the agent: Fix the sum",
        "Changed",
        "Created",
        "Renamed from old.ts",
    ];
    assert_eq!(details_of(&rt), details);

    let turn = history(&rt).last_turn().unwrap().number;
    let of = |path: &str| row(Node::Since(turn, path.into()));
    run(&mut rt, REVERT, &[(ELEMENT, &of("a.ts"))]);
    wait_until(&mut rt, "one file is back", |_| {
        on_the_disk(&project, "a.ts").as_deref() == Some("mine")
    });
    block_on(history(&rt).look());
    until_rows(&mut rt, 2);

    run(&mut rt, UNDO_TURN, &[]);
    let asked = until_asked(&mut rt);
    assert!(asked.starts_with("3 files change, 2 of them go"), "{asked}");
    agree(&mut rt);
    wait_until(&mut rt, "all is back", |_| {
        on_the_disk(&project, "old.ts").as_deref() == Some("old")
            && on_the_disk(&project, "other.ts").is_none()
            && on_the_disk(&project, "new.ts").is_none()
    });
    assert_eq!(on_the_disk(&project, "a.ts").as_deref(), Some("mine"));
    block_on(history(&rt).look());
    wait_until(&mut rt, "nothing is left", |s| {
        rows(s) == ["The files are what they were at this message"]
    });

    // The next message begins another turn.
    begin(&mut rt, "");
    run(&mut rt, SHOW_TURN, &[]);
    until_the_first_detail(&mut rt, "A message to the agent");
}

/// L37, LG-142: a file that got another name since the message has the old one back by its own row; the others stay.
#[test]
fn l37_lg142_one_renamed_file_of_the_turn() {
    let trash = tempfile::tempdir().unwrap();
    let _trashed = writes::trash_into(trash.path());
    let project = TestProject::new().file("a.ts", "a").file("old.ts", "old");
    let mut rt = window(&project);
    begin(&mut rt, "Rename it");
    write(&mut rt, &project, "a.ts", Some("first"));
    let root = project.root();
    fs::rename(root.join("old.ts"), root.join("other.ts")).unwrap();
    run(&mut rt, SHOW_TURN, &[]);
    until_rows(&mut rt, 2);
    let turn = history(&rt).last_turn().unwrap().number;
    let renamed = row(Node::Since(turn, "other.ts".into()));
    run(&mut rt, REVERT, &[(ELEMENT, &renamed)]);
    until_asked(&mut rt);
    agree(&mut rt);
    wait_until(&mut rt, "the old name", |_| {
        on_the_disk(&project, "old.ts").as_deref() == Some("old")
            && on_the_disk(&project, "other.ts").is_none()
    });
    assert_eq!(on_the_disk(&project, "a.ts").as_deref(), Some("first"));
}

/// UI-159: the history of the selected lines has only the states in which they changed.
#[test]
fn u18_ui159_the_history_of_a_selection() {
    let project = TestProject::new().file("a.ts", "one\ntwo\nthree\n");
    let mut rt = window(&project);
    write(&mut rt, &project, "a.ts", Some("one\nTWO\nthree\n"));
    write(&mut rt, &project, "a.ts", Some("zero\none\nTWO\nTHREE\n"));
    open_file(&mut rt, "a.ts");
    // `TWO`: it was `two` in the first state only.
    select(&mut rt, 9..12);
    run(&mut rt, SHOW_SELECTION, &[]);
    until_rows(&mut rt, 1);
    let shown = rt.state.tool_windows.rows(WINDOW);
    assert!(shown[0].contains("a.ts"), "{shown:?}");
    run(&mut rt, SHOW, &[]);
    until_rows(&mut rt, 3);
}

/// A file with changes that are not saved: Undo This Change leaves it alone, Revert to This State changes the document, so
/// undo gives the person's text back.
#[test]
fn u18_ui159_what_is_not_saved_is_not_lost() {
    let project = TestProject::new()
        .file("a.ts", "one")
        .settings("[editor]\nautosave = false\n");
    let mut rt = window(&project);
    write(&mut rt, &project, "a.ts", Some("two"));
    open_file(&mut rt, "a.ts");
    type_text(&mut rt, "mine ");
    let two = row(Node::State(number(&rt, 0)));
    run(&mut rt, SHOW, &[]);
    until_rows(&mut rt, 2);
    run(&mut rt, UNDO, &[(ELEMENT, &two)]);
    settle(&mut rt, 10);
    assert_eq!(rt.state.editor.front().unwrap().edit.text, "mine two");
    run(&mut rt, REVERT, &[(ELEMENT, &Node::First.id())]);
    wait_until(&mut rt, "the first text", |s| {
        s.editor.front().is_some_and(|tab| tab.edit.text == "one")
    });
    press_keys(&mut rt, "escape");
    run(&mut rt, "editor.undo", &[]);
    assert_eq!(rt.state.editor.front().unwrap().edit.text, "mine two");
}

/// UI-159: the history goes only after a question; turned off by the setting it says so.
#[test]
fn u18_ui159_the_history_is_cleared_after_a_question() {
    let project = TestProject::new().file("a.ts", "one");
    let mut rt = window(&project);
    write(&mut rt, &project, "a.ts", Some("two"));
    run(&mut rt, CLEAR, &[]);
    until_asked(&mut rt);
    press_keys(&mut rt, "enter");
    settle(&mut rt, 5);
    assert_eq!(history(&rt).records().len(), 1, "Cancel is first");
    run(&mut rt, CLEAR, &[]);
    until_asked(&mut rt);
    agree(&mut rt);
    wait_until(&mut rt, "it is empty", |s| {
        let project = s.project.as_ref().unwrap();
        project.local_history.records().is_empty()
    });
    assert_eq!(on_the_disk(&project, "a.ts").as_deref(), Some("two"));

    // By the setting, as a person does: the history reads it a little after the project is open, whatever it was told before.
    let settings = rt.state.project.as_ref().unwrap().settings.clone();
    let set = settings.set(SettingsLayer::User, super::ENABLED, false);
    block_on(set.unwrap()).unwrap();
    run(&mut rt, SHOW_PROJECT, &[]);
    wait_until(&mut rt, "it says that it is off", |s| {
        rows(s)
            .iter()
            .any(|row| row.contains("The local history is off"))
    });
}

/// The settings of the history, with what is kept without them.
#[test]
fn u18_ui159_the_settings_of_the_history() {
    let project = TestProject::new();
    let rt = window(&project);
    let of = |rt: &Runtime<State>| wanted(&rt.state.project.as_ref().unwrap().settings);
    let expected = Wanted {
        is_on: true,
        days: 5,
        megabytes: 200,
        without: Vec::new(),
    };
    assert_eq!(of(&rt), expected);
    let project = TestProject::new()
        .settings("[local-history]\nenabled = false\ndays = 2\nsize = 50\nexclude = [\"*.log\"]\n");
    let mut rt = headless(State::opening(project.startup(), None), false);
    until_open(&mut rt);
    let expected = Wanted {
        is_on: false,
        days: 2,
        megabytes: 50,
        without: vec!["*.log".into()],
    };
    wait_until(&mut rt, "the settings", |s| {
        s.project
            .as_ref()
            .is_some_and(|project| wanted(&project.settings) == expected)
    });
}
