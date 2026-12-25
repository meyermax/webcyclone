//! The tab of the history of a file (G15, docs/decisions/0197), on the sources of the tests: the tab, what is done with
//! its commits and its end. The difference beside them needs the plugin: `crates/app/tests/git_views`.

use super::*;
use crate::{
    history::show::{ALL_BRANCHES, ALL_FILES, CLOSE, HISTORY_TAB},
    hosting::{COPY_COMMIT, OPEN_COMMIT},
    views::{HISTORY_BAR, HISTORY_PATH},
};

fn asked(path: &str, from: Option<u32>) -> AskedFile {
    AskedFile {
        path: path.into(),
        from: from.map(id),
    }
}

/// Asks the window for the history of a file, which has the commits 10, 11 and 12.
fn ask(window: &mut Opened, file: AskedFile) -> Arc<Fake> {
    let history = Fake::new();
    for commit in 10..13 {
        let message = format!("Message {commit}");
        history.commit_has(commit, &message, &[(ChangeKind::Modified, &file.path)]);
    }
    *window.source.history.lock().unwrap() = Some(history.clone());
    window.source.state.ask_file(file);
    window.settle();
    history.start(refs(10));
    history.give(Fed::Part(flat(10, 13)));
    history.done();
    window.settle();
    history
}

/// The labels of the tabs, and the one in front.
fn tabs(window: &Opened) -> (Vec<String>, String) {
    let tabs = window.rt.state.view.content_tabs().unwrap();
    let labels = tabs.tabs.into_iter().map(|tab| tab.label);
    (labels.collect(), tabs.selected)
}

fn text_of(window: &Opened, key: &str) -> Option<String> {
    found(&window.rt, key)?.text
}

/// G15, GT-120: a command shows the history of a file in a tab of its own, which has the name of the file: its commits, the
/// path and the message of the selected one. The commands of a commit and of a file get what is selected there. Closed, the
/// log is there as it was.
#[test]
fn g15_gt120_the_history_of_a_file_is_a_tab() {
    let mut window = open_with(5, (1200., 700.), false);
    window.click(&commit_key(3));
    let names = |names: &[&str]| -> Vec<String> { names.iter().map(|it| (*it).into()).collect() };
    let without = names(&["Log", "Console"]);
    assert_eq!(tabs(&window), (without.clone(), "log".into()));
    assert!(window.rt.state.view.select_tab(HISTORY_TAB).is_err());

    let history = ask(&mut window, asked("src/a.ts", None));
    let with = names(&["Log", "History: a.ts", "Console"]);
    assert_eq!(tabs(&window), (with.clone(), HISTORY_TAB.into()));
    assert_eq!(text_of(&window, HISTORY_PATH).as_deref(), Some("src/a.ts"));
    assert_eq!(window.chosen(), (Some(10), Vec::new()));
    assert_eq!(rows_of(&window.rt, LIST).len(), 3);
    let message = |window: &Opened| text_of(window, &message_key(0)).unwrap_or_default();
    assert_eq!(message(&window), "Message 10");
    window.click(&commit_key(1));
    assert_eq!(message(&window), "Message 11");
    assert_eq!(window.focused().as_deref(), Some(LIST));
    assert!(window.rt.active_key_context().has_tag(FILE_SELECTED));
    run(&mut window.rt, file::GET);
    let ran = std::mem::take(&mut *history.ran_on_files.lock().unwrap());
    assert_eq!(ran, ["git.log-file-get 11..11 src/a.ts"]);
    let copied = run_and_take(&mut window, COPY_REVISION);
    assert_eq!(copied, Some(id(11).to_string()));

    // The difference of the file: Enter, two clicks and the command.
    window.press(&[Key::Enter]);
    double_click(&mut window.rt, &commit_key(2));
    window.settle();
    run(&mut window.rt, SHOW_DIFF);
    let opened = history.opened.lock().unwrap().clone();
    let of = |commit: u32| format!("{} src/a.ts", id(commit).to_hex_with_len(6));
    assert_eq!(opened, [of(11), of(12), of(12)]);
    window.press(&[Key::Right]);
    assert_eq!(window.focused().as_deref(), Some(LIST), "no files to go to");

    window.rt.state.view.select_tab("log").unwrap();
    window.settle();
    assert_eq!(window.chosen(), (Some(3), Vec::new()));
    window.rt.state.view.select_tab(HISTORY_TAB).unwrap();
    window.settle();
    assert_eq!(window.chosen(), (Some(12), Vec::new()));
    run(&mut window.rt, CLOSE);
    window.settle();
    assert_eq!(tabs(&window), (without, "log".into()));
    assert_eq!(window.chosen(), (Some(3), Vec::new()));
}

/// G15, GT-120: the button of the branches shows the commits of all of them and of the current one again; a history up to
/// a commit has none, and says where it begins. Another file takes the place of the one before.
#[test]
fn g15_gt120_the_branches_of_the_history() {
    let mut window = open_with(5, (1200., 700.), false);
    let history = ask(&mut window, asked("src/a.ts", None));
    history.state.set_branch(Some(HEAD.into()));
    window.settle();
    let bar = |window: &Opened| {
        let elements = window.rt.elements().into_iter();
        let bar = element(&window.rt, HISTORY_BAR).path;
        let texts = elements
            .filter(|it| it.path.starts_with(&bar))
            .filter_map(|it| it.text);
        texts.collect::<Vec<_>>()
    };
    assert_eq!(bar(&window), ["src/a.ts", "Commits of the current branch"]);
    let shows_all = is_checked(&window.rt, ALL_BRANCHES);
    assert_eq!(shows_all.as_deref(), Some("unchecked"));
    window.host.take_ran();
    window.click(ALL_BRANCHES);
    assert_eq!(window.host.take_ran(), [ALL_BRANCHES]);
    run(&mut window.rt, ALL_BRANCHES);
    window.settle();
    assert_eq!(history.state.filter().branch, None);
    assert_eq!(bar(&window), ["src/a.ts", "Commits of all branches"]);
    run(&mut window.rt, ALL_BRANCHES);
    window.settle();
    assert_eq!(history.state.filter().branch.as_deref(), Some(HEAD));

    ask(&mut window, asked("b.ts", Some(10)));
    assert_eq!(tabs(&window).0, ["Log", "History: b.ts", "Console"]);
    let up_to = format!("Commits up to {}", id(10).to_hex_with_len(8));
    assert_eq!(bar(&window), ["b.ts".to_owned(), up_to]);
    assert!(found(&window.rt, ALL_BRANCHES).is_none());
}

/// G15, GT-120, GT-121: the menu of a commit of the history is about the file in it; Show All Affected Files and the hash
/// in a message go to the log.
#[test]
fn g15_gt121_the_menu_and_the_way_to_the_log() {
    let mut window = open_with(20, (1200., 700.), false);
    let history = ask(&mut window, asked("src/a.ts", None));
    right_click(&mut window.rt, &commit_key(1));
    window.settle();
    let on = |is_one: bool| {
        [
            (SHOW_DIFF, true),
            (file::COMPARE_WITH_LOCAL, true),
            (file::COMPARE_BEFORE, true),
            (file::OPEN_REVISION, true),
            (file::GET, true),
            (ALL_FILES, is_one),
            (COPY_REVISION, true),
            (COPY_COMMIT, is_one),
            (OPEN_COMMIT, is_one),
        ]
        .map(|(command, available)| (command.to_owned(), available))
    };
    assert_eq!(window.host.take_menu(), on(true));
    assert_eq!(window.chosen(), (Some(11), Vec::new()));
    run(&mut window.rt, ALL_FILES);
    let shown = std::mem::take(&mut *history.shown_in_log.lock().unwrap());
    assert_eq!(shown, [id(11).to_string()]);
    window.press_with(also(), 2);
    right_click(&mut window.rt, &commit_key(1));
    window.settle();
    assert_eq!(window.host.take_menu(), on(false));

    // The log comes to the front with the commit.
    window.source.state.select(id(11).to_string());
    window.settle();
    assert_eq!(tabs(&window).1, "log");
    assert_eq!(window.chosen(), (Some(11), Vec::new()));
}

/// G15, GT-122: the history of a folder is the log, which comes to the front from another tab.
#[test]
fn g15_gt122_the_log_comes_to_the_front() {
    let mut window = open_with(5, (1200., 700.), false);
    let console = crate::console::CONSOLE_TAB;
    window.rt.state.view.select_tab(console).unwrap();
    window.source.state.set_path(Some("src".into()));
    window.settle();
    assert_eq!(tabs(&window).1, console, "a filter alone shows nothing");
    window.source.state.show_the_log();
    window.settle();
    assert_eq!(tabs(&window).1, "log");
}

/// G15: a file that no commit of the branch changed says so.
#[test]
fn g15_a_file_without_a_history() {
    let mut window = open_with(5, (1200., 700.), false);
    let history = Fake::new();
    *window.source.history.lock().unwrap() = Some(history.clone());
    window.source.state.ask_file(asked("new.ts", None));
    window.settle();
    history.start(refs(10));
    history.done();
    window.settle();
    let words = text_of(&window, &format!("{LIST}-empty"));
    assert_eq!(words.as_deref(), Some("No commit has changed this file"));
}
