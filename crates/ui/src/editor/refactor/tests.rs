//! The refactorings in the window (docs/decisions/0187): on `rune::Runtime` without a window, with the core on a temporary
//! project. The plugin of the search is not in this crate: the files are read without it; with it they are in
//! `crates/app/tests/tool_windows/files.rs`.

use std::{
    fs,
    os::unix::fs::PermissionsExt as _,
    time::{Duration, Instant},
};

use rune::Runtime;
use webcyclone_core::api::{
    commands::Argument, errors::ApiError, search::SearchOptions, values::Value,
};

use super::{
    asked::{
        self, CANCEL_REFACTORING, DO_REFACTOR, MENTIONS, MOVE, PREVIEW, REFERENCES, RENAME_FILE,
    },
    preview,
    view::{
        CANCEL_ID, DIALOG, ERROR_ID, MENTIONS_ID, MOVE_ONLY_ID, NAMES_DETAIL_ID, PREVIEW_ID,
        REFACTOR_ID, REFERENCES_ID, UPDATE_ID, directory_key,
    },
};
use crate::{
    editor::{
        files::{MOVE_FILE, OTHERS, TO},
        language::windows::FIND_WINDOW,
        plugin::PATH,
        tests::{answer_of, open, typed, window},
    },
    find_in_files::live::{self, Asked},
    find_window::{Found, RERUN, selected_place, view::tab_key},
    testing::{TestProject, click, element_text, press_keys, settle, type_text, wait_until},
    tool_windows::{action_key, row_key},
    window::State,
};

const USER: &str = "import { deep } from './deep/x';\n\nexport const user = deep;\n";
const MAIN: &str = "import { user } from './user';\n\n// user.ts has the user.\nuser;\n";
const OTHER: &str = "export * from '../src/user.js';\nconst name = 'src/user.ts';\n";

/// `src/main.ts` and `lib/other.ts` import `src/user.ts`, which imports `src/deep/x.ts`.
fn project(update: &str) -> TestProject {
    TestProject::new()
        .settings(&format!(
            "[editor]\nautosave = false\nupdate-imports = \"{update}\"\n"
        ))
        .file("src/user.ts", USER)
        .file("src/main.ts", MAIN)
        .file("src/deep/x.ts", "export const deep = 1;\n")
        .file("lib/other.ts", OTHER)
}

fn ran(rt: &mut Runtime<State>, command: &str, args: Vec<Argument>) -> Result<(), String> {
    let calls = rt.state.project.as_ref().expect("a project").calls.clone();
    let call = calls.run_command_by_person(command, args);
    let answer = answer_of(rt, call.expect("the command is registered"));
    settle(rt, 2);
    answer.map_err(|error: ApiError| error.code)
}

fn paths(from: &str, to: &str) -> Vec<Argument> {
    vec![Argument::new(PATH, from), Argument::new(TO, to)]
}

fn moved(rt: &mut Runtime<State>, from: &str, to: &str) -> Result<(), String> {
    ran(rt, MOVE_FILE, paths(from, to))
}

fn disk(project: &TestProject, path: &str) -> String {
    fs::read_to_string(project.root().join(path)).unwrap_or_else(|_| format!("no {path}"))
}

fn text(rt: &Runtime<State>, path: &str) -> String {
    let tab = rt.state.editor.named(path);
    tab.map_or_else(|| format!("no tab {path}"), |tab| tab.edit.text.clone())
}

fn until_disk(rt: &mut Runtime<State>, project: &TestProject, path: &str, expected: &str) {
    wait_until(rt, &format!("{path} on the disk"), |_| {
        disk(project, path) == expected
    });
}

fn cards(rt: &Runtime<State>) -> usize {
    rt.state.shell.cards.commands.len()
}

fn said(rt: &Runtime<State>, key: &str) -> String {
    element_text(rt, key).unwrap_or_default()
}

/// NV-138, UI-62: the imports of the file and the ones in it are right after it moved, in a document with changes that are
/// not saved, in a file that nobody opened, in the file itself; one Undo takes all of it back, the file too.
#[test]
fn n17_nv138_the_imports_move_with_the_file_and_one_undo_takes_all_back() {
    let project = project("always");
    let mut rt = window(&project);
    open(&mut rt, "src/user.ts");
    open(&mut rt, "src/main.ts");
    typed(&mut rt, ";");
    assert_eq!(moved(&mut rt, "src/user.ts", "src/deep/client.ts"), Ok(()));
    let main = format!(";{}", MAIN.replace("./user'", "./deep/client'"));
    assert_eq!(text(&rt, "src/main.ts"), main);
    assert_eq!(disk(&project, "src/main.ts"), MAIN, "not saved");
    let other = OTHER.replace("src/user.js", "src/deep/client.js");
    assert_eq!(disk(&project, "lib/other.ts"), other, "not the string");
    let user = USER.replace("./deep/x", "./x");
    assert_eq!(text(&rt, "src/deep/client.ts"), user);
    assert_eq!(disk(&project, "src/user.ts"), "no src/user.ts");

    press_keys(&mut rt, "cmd-z");
    wait_until(&mut rt, "the tab has its name again", |s| {
        s.editor.named("src/user.ts").is_some()
    });
    until_disk(&mut rt, &project, "lib/other.ts", OTHER);
    assert_eq!(text(&rt, "src/main.ts"), format!(";{MAIN}"));
    assert_eq!(text(&rt, "src/user.ts"), USER);
    assert_eq!(disk(&project, "src/user.ts"), USER);
    assert_eq!(
        disk(&project, "src/deep/client.ts"),
        "no src/deep/client.ts"
    );
    assert_eq!(cards(&rt), 0);
}

/// N17: a directory with what it has.
#[test]
fn n17_nv138_the_imports_move_with_a_directory() {
    let project = project("always");
    let mut rt = window(&project);
    assert_eq!(moved(&mut rt, "src/deep", "lib/deeper"), Ok(()));
    let user = USER.replace("./deep/x", "../lib/deeper/x");
    assert_eq!(disk(&project, "src/user.ts"), user);
    assert_eq!(moved(&mut rt, "src", "app"), Ok(()));
    assert_eq!(disk(&project, "app/user.ts"), user, "as near as before");
    let other = OTHER.replace("../src/user", "../app/user");
    assert_eq!(disk(&project, "lib/other.ts"), other);
    assert_eq!(cards(&rt), 0);
}

/// LG-033: by itself the move asks, when there is something to change; the answers change the imports or not, Cancel leaves
/// the file.
#[test]
fn n17_lg033_a_move_asks_about_the_imports() {
    let project = project("ask");
    let mut rt = window(&project);
    let asks = |rt: &mut Runtime<State>, from: &str, to: &str| {
        assert_eq!(moved(rt, from, to), Ok(()));
        assert!(said(rt, NAMES_DETAIL_ID).contains(to), "asked about {to}");
        assert_ne!(disk(&project, from), format!("no {from}"), "not yet");
        settle(rt, 30);
    };
    asks(&mut rt, "src/user.ts", "src/client.ts");
    click(&mut rt, CANCEL_ID);
    settle(&mut rt, 2);
    assert!(rt.state.editor.parts.refactor.dialog.is_none());
    assert_eq!(disk(&project, "src/user.ts"), USER);

    asks(&mut rt, "src/user.ts", "src/client.ts");
    click(&mut rt, MOVE_ONLY_ID);
    until_disk(&mut rt, &project, "src/client.ts", USER);
    settle(&mut rt, 2);
    assert_eq!(disk(&project, "src/main.ts"), MAIN);
    assert_eq!(moved(&mut rt, "src/client.ts", "src/user.ts"), Ok(()));
    assert_eq!(disk(&project, "src/user.ts"), USER, "nothing names it");

    asks(&mut rt, "src/user.ts", "src/client.ts");
    click(&mut rt, UPDATE_ID);
    let main = MAIN.replace("./user'", "./client'");
    until_disk(&mut rt, &project, "src/main.ts", &main);
    assert_eq!(disk(&project, "src/client.ts"), USER);
}

/// LG-033: never changes nothing and does not ask; the argument of the command is stronger.
#[test]
fn n17_lg033_a_move_leaves_the_imports_when_the_setting_says_so() {
    let project = project("never");
    let mut rt = window(&project);
    assert_eq!(moved(&mut rt, "src/user.ts", "src/client.ts"), Ok(()));
    assert_eq!(disk(&project, "src/client.ts"), USER);
    assert_eq!(disk(&project, "src/main.ts"), MAIN);
    let mut args = paths("src/deep/x.ts", "src/deep/y.ts");
    args.push(Argument::new(REFERENCES, Value::Boolean(true)));
    assert_eq!(ran(&mut rt, MOVE_FILE, args), Ok(()));
    let user = USER.replace("deep/x", "deep/y");
    assert_eq!(disk(&project, "src/client.ts"), user);
}

/// UI-62: the dialog Rename has the name selected without its end; an answer that cannot be done says why and stays; the
/// ticks say what is changed.
#[test]
fn n17_ui62_the_dialog_renames_the_file_with_its_names() {
    let project = project("ask");
    let mut rt = window(&project);
    open(&mut rt, "src/user.ts");
    assert_eq!(ran(&mut rt, RENAME_FILE, Vec::new()), Ok(()), "the front");
    settle(&mut rt, 30);
    type_text(&mut rt, "main");
    let field = |s: &mut State| asked::where_to(&mut s.editor).map(|it| it.field.text.clone());
    assert_eq!(field(&mut rt.state).as_deref(), Some("main.ts"));
    press_keys(&mut rt, "enter");
    wait_until(
        &mut rt,
        "why the name is not taken",
        |s| matches!(&s.editor.parts.refactor.dialog, Some(asked::Dialog::WhereTo(it)) if it.error.is_some()),
    );
    settle(&mut rt, 1);
    assert!(said(&rt, ERROR_ID).contains("has a file"));
    for (typed, why) in [("", "Type a name"), ("a/b.ts", "without /")] {
        press_keys(&mut rt, "cmd-a");
        press_keys(&mut rt, "backspace");
        type_text(&mut rt, typed);
        press_keys(&mut rt, "enter");
        settle(&mut rt, 1);
        assert!(said(&rt, ERROR_ID).contains(why), "{typed:?}");
    }
    press_keys(&mut rt, "cmd-a");
    type_text(&mut rt, "client.ts");
    click(&mut rt, MENTIONS_ID);
    settle(&mut rt, 1);
    click(&mut rt, REFACTOR_ID);
    let main = MAIN
        .replace("./user'", "./client'")
        .replace("// user.ts", "// client.ts");
    until_disk(&mut rt, &project, "src/main.ts", &main);
    let other = OTHER
        .replace("src/user.js", "src/client.js")
        .replace("src/user.ts", "src/client.ts");
    assert_eq!(disk(&project, "lib/other.ts"), other);
    assert!(rt.find(DIALOG).is_none(), "the dialog is closed");
    assert_eq!(cards(&rt), 0);

    // Without the first tick only the file.
    assert_eq!(ran(&mut rt, RENAME_FILE, Vec::new()), Ok(()));
    settle(&mut rt, 30);
    type_text(&mut rt, "guest");
    click(&mut rt, REFERENCES_ID);
    settle(&mut rt, 1);
    click(&mut rt, REFACTOR_ID);
    until_disk(&mut rt, &project, "src/guest.ts", USER);
    settle(&mut rt, 2);
    assert_eq!(disk(&project, "src/main.ts"), main);
}

/// UI-61: F6 in a text asks where its file goes; the directories that go on from what is typed are under the field, the
/// keys choose one.
#[test]
fn n17_ui61_the_dialog_moves_the_file_to_a_directory() {
    let project = project("ask");
    let mut rt = window(&project);
    open(&mut rt, "src/user.ts");
    press_keys(&mut rt, "f6");
    wait_until(&mut rt, "the dialog Move", |s| {
        s.editor.parts.refactor.dialog.is_some()
    });
    settle(&mut rt, 30);
    let offered = |rt: &mut Runtime<State>, expected: &[&str]| {
        wait_until(rt, &format!("{expected:?}"), |s| {
            matches!(&s.editor.parts.refactor.dialog, Some(asked::Dialog::WhereTo(it))
                if it.directories == expected)
        });
        settle(rt, 1);
    };
    type_text(&mut rt, "src/");
    offered(&mut rt, &["src/deep"]);
    assert!(rt.find(&directory_key(0)).is_some());
    press_keys(&mut rt, "down");
    press_keys(&mut rt, "enter");
    offered(&mut rt, &[]);
    press_keys(&mut rt, "cmd-a");
    type_text(&mut rt, "nowhere");
    press_keys(&mut rt, "enter");
    wait_until(
        &mut rt,
        "no such directory",
        |s| matches!(&s.editor.parts.refactor.dialog, Some(asked::Dialog::WhereTo(it)) if it.error.is_some()),
    );
    press_keys(&mut rt, "cmd-a");
    type_text(&mut rt, "src/deep");
    press_keys(&mut rt, "enter");
    let main = MAIN.replace("./user'", "./deep/user'");
    until_disk(&mut rt, &project, "src/main.ts", &main);
    wait_until(&mut rt, "the tab follows", |s| {
        s.editor
            .front()
            .is_some_and(|tab| tab.name == "src/deep/user.ts")
    });
    assert_eq!(cards(&rt), 0);
}

/// N17: Escape and the same name change nothing.
#[test]
fn n17_a_dialog_that_is_left_changes_nothing() {
    let project = project("always");
    let mut rt = window(&project);
    let args = || vec![Argument::new(PATH, "src/user.ts")];
    for (command, key) in [
        (RENAME_FILE, "escape"),
        (RENAME_FILE, "enter"),
        (MOVE, "enter"),
    ] {
        assert_eq!(ran(&mut rt, command, args()), Ok(()));
        settle(&mut rt, 30);
        press_keys(&mut rt, key);
        settle(&mut rt, 2);
        assert!(rt.state.editor.parts.refactor.dialog.is_none(), "{key}");
        assert_eq!(disk(&project, "src/user.ts"), USER);
    }
}

/// N17: when the names cannot be changed the file is where it was, and nothing says another name.
#[test]
fn n17_a_move_whose_names_cannot_be_changed_is_not_made() {
    let project = project("always");
    let mut rt = window(&project);
    let lib = project.root().join("lib");
    let permissions = |mode| fs::set_permissions(&lib, fs::Permissions::from_mode(mode));
    permissions(0o555).unwrap();
    let failed = moved(&mut rt, "src/user.ts", "src/client.ts");
    permissions(0o755).unwrap();
    assert_eq!(failed, Err("documents.unwritable".into()));
    assert_eq!(disk(&project, "src/user.ts"), USER);
    assert_eq!(disk(&project, "src/client.ts"), "no src/client.ts");
    assert_eq!(disk(&project, "src/main.ts"), MAIN);
    assert_eq!(disk(&project, "lib/other.ts"), OTHER);
}

/// N17: in the text of the file that moved Undo takes back what was typed, then the move. In the window Project it is in
/// `crates/app/tests/tool_windows/files.rs`.
#[test]
fn n17_undo_moves_a_file_back() {
    let project = project("always");
    let mut rt = window(&project);
    open(&mut rt, "src/deep/x.ts");
    assert_eq!(moved(&mut rt, "src/deep/x.ts", "src/deep/y.ts"), Ok(()));
    typed(&mut rt, "/");
    press_keys(&mut rt, "cmd-z");
    settle(&mut rt, 2);
    assert!(
        rt.state.editor.named("src/deep/y.ts").is_some(),
        "the typing"
    );
    press_keys(&mut rt, "cmd-z");
    wait_until(&mut rt, "the file is back", |s| {
        s.editor.named("src/deep/x.ts").is_some()
    });
    until_disk(&mut rt, &project, "src/user.ts", USER);
    assert_eq!(cards(&rt), 0);
}

/// N17: the words of comments and strings change only when the person asks for them.
#[test]
fn n17_the_comments_and_the_strings_change_when_they_are_asked_for() {
    let project = project("always").file("README.md", "The user is in src/user.ts.\n");
    let mut rt = window(&project);
    let mut args = paths("src/user.ts", "src/client.ts");
    args.push(Argument::new(MENTIONS, Value::Boolean(true)));
    assert_eq!(ran(&mut rt, MOVE_FILE, args), Ok(()));
    assert_eq!(
        disk(&project, "README.md"),
        "The user is in src/client.ts.\n"
    );
    assert!(disk(&project, "src/main.ts").contains("// client.ts has the user."));
}

/// Waits for the preview of `src/user.ts` that becomes `src/client.ts`: its two files are in the window Find.
fn until_previewed(rt: &mut Runtime<State>) {
    wait_until(rt, "the preview in the window Find", |s| {
        let rows = s.tool_windows.rows(FIND_WINDOW);
        let has = |name: &str| rows.iter().any(|row| row.contains(name));
        preview::is_shown(s) && has("lib/other.ts") && has("src/main.ts")
    });
    settle(rt, 30);
}

/// The window Find says that it has nothing.
/// Clicks a row that the window may still have to lay out: on a busy machine it comes frames later than its text.
fn click_when_there(rt: &mut Runtime<State>, key: &str) {
    let deadline = Instant::now() + Duration::from_secs(20);
    while rt.find(key).is_none() {
        assert!(Instant::now() < deadline, "waited in vain for {key}");
        settle(rt, 1);
        std::thread::sleep(Duration::from_millis(5));
    }
    click(rt, key);
}

fn is_put_away(s: &State) -> bool {
    let rows = s.tool_windows.rows(FIND_WINDOW);
    !preview::is_shown(s) && !rows.iter().any(|row| row.contains("src/main.ts"))
}

fn previewed(rt: &mut Runtime<State>) {
    let mut args = paths("src/user.ts", "src/client.ts");
    args.push(Argument::new(PREVIEW, Value::Boolean(true)));
    assert_eq!(ran(rt, MOVE_FILE, args), Ok(()));
    until_previewed(rt);
}

/// UI-62: Preview of the dialog shows the places in the window Find and changes nothing; Do Refactor leaves out the file
/// without its tick, and one Undo takes back what was done.
#[test]
fn n17_ui62_the_preview_leaves_out_what_has_no_tick() {
    let project = project("ask");
    let mut rt = window(&project);
    open(&mut rt, "src/user.ts");
    assert_eq!(ran(&mut rt, RENAME_FILE, Vec::new()), Ok(()));
    settle(&mut rt, 30);
    type_text(&mut rt, "client");
    click(&mut rt, PREVIEW_ID);
    until_previewed(&mut rt);
    assert_eq!(disk(&project, "src/user.ts"), USER, "nothing is done yet");
    assert_eq!(disk(&project, "src/main.ts"), MAIN);

    let other = row_key(FIND_WINDOW, "preview-file:code:0");
    click(&mut rt, &format!("{other}/check"));
    let summary = |s: &State, places: &str| {
        let rows = s.tool_windows.rows(FIND_WINDOW);
        rows.first().is_some_and(|row| row.contains(places))
    };
    wait_until(&mut rt, "one place is left", |s| {
        summary(s, "change: 1, files: 1")
    });
    settle(&mut rt, 2);
    click(&mut rt, &action_key(FIND_WINDOW, DO_REFACTOR));
    let main = MAIN.replace("./user'", "./client'");
    until_disk(&mut rt, &project, "src/main.ts", &main);
    assert_eq!(disk(&project, "src/client.ts"), USER);
    assert_eq!(disk(&project, "lib/other.ts"), OTHER, "without its tick");
    wait_until(&mut rt, "the window has no preview", is_put_away);
    assert_eq!(cards(&rt), 0);

    wait_until(&mut rt, "the tab follows and the undo is kept", |s| {
        s.editor.named("src/client.ts").is_some() && s.editor.groups.has_files()
    });
    // The tab is in front already: the focus is what has to come out of the window Find.
    rt.update(|s, _| {
        crate::editor::take_focus(&mut s.editor);
    });
    settle(&mut rt, 2);
    press_keys(&mut rt, "cmd-z");
    until_disk(&mut rt, &project, "src/user.ts", USER);
    until_disk(&mut rt, &project, "src/main.ts", MAIN);
}

/// N17: Cancel forgets the refactoring; a move with nothing to change has no preview.
#[test]
fn n17_a_preview_that_is_cancelled_changes_nothing() {
    let project = project("ask").file("alone.ts", "1;\n");
    let mut rt = window(&project);
    previewed(&mut rt);
    click(&mut rt, &action_key(FIND_WINDOW, CANCEL_REFACTORING));
    wait_until(&mut rt, "the window is empty", is_put_away);
    assert_eq!(
        ran(&mut rt, DO_REFACTOR, Vec::new()),
        Ok(()),
        "nothing waits"
    );
    assert_eq!(disk(&project, "src/user.ts"), USER);
    assert_eq!(disk(&project, "src/main.ts"), MAIN);

    let mut args = paths("alone.ts", "lonely.ts");
    args.push(Argument::new(PREVIEW, Value::Boolean(true)));
    assert_eq!(ran(&mut rt, MOVE_FILE, args), Ok(()));
    assert_eq!(disk(&project, "lonely.ts"), "1;\n");
    assert!(!preview::is_shown(&rt.state));
}

/// N17: a file that changed since the preview stops the refactoring before anything is changed.
#[test]
fn n17_a_preview_that_is_out_of_date_is_not_done() {
    let project = project("ask");
    let mut rt = window(&project);
    previewed(&mut rt);
    let main = format!("// new\n{MAIN}");
    fs::write(project.root().join("src/main.ts"), &main).unwrap();
    let done = ran(&mut rt, DO_REFACTOR, Vec::new());
    assert_eq!(done, Err("documents.stale".into()));
    assert_eq!(disk(&project, "src/user.ts"), USER);
    assert_eq!(disk(&project, "src/client.ts"), "no src/client.ts");
    assert_eq!(disk(&project, "src/main.ts"), main);
    assert_eq!(disk(&project, "lib/other.ts"), OTHER);
}

/// N17: the lines of a search that still goes on leave the preview alone; a new search puts it away.
#[test]
fn n17_a_new_search_puts_the_preview_away() {
    let project = project("ask");
    let mut rt = window(&project);
    let link = rt.state.editor.link.as_ref().expect("the services");
    let shared = link.windows.shared().expect("the windows are connected");
    let options = SearchOptions {
        directory: None,
        match_case: false,
        whole_word: false,
        regular_expression: false,
        files: Vec::new(),
    };
    let asked = Asked::of("user".into(), options);
    let searching = Found::of_lines(asked, &live::Found::default());
    let tab = shared.find.show(searching.clone());
    let is_there = |s: &State| {
        let rows = s.tool_windows.rows(FIND_WINDOW);
        is_put_away(s) && rows.iter().any(|row| row.contains("user"))
    };
    wait_until(&mut rt, "the search in the window Find", is_there);
    settle(&mut rt, 30);
    assert!(rt.find(&tab_key(tab)).is_some());
    previewed(&mut rt);
    // The tabs and the buttons of the searches wait behind it.
    assert!(rt.find(&tab_key(tab)).is_none());
    assert!(rt.find(&action_key(FIND_WINDOW, RERUN)).is_none());
    // The code beside the list is the one of its rows.
    click_when_there(&mut rt, &row_key(FIND_WINDOW, "preview-place:0:0"));
    settle(&mut rt, 2);
    let place = selected_place(&rt.state).expect("a line that changes");
    assert_eq!((&*place.path, place.range.start.line), ("lib/other.ts", 0));
    assert!(shared.find.update(tab, searching.clone()));
    settle(&mut rt, 5);
    assert!(
        preview::is_shown(&rt.state),
        "it goes on behind the preview"
    );
    shared.find.show(searching);
    assert!(!preview::is_shown(&rt.state));
    wait_until(&mut rt, "the search is back", is_there);
    settle(&mut rt, 2);
    assert!(rt.find(&tab_key(tab)).is_some());
    assert!(rt.find(&action_key(FIND_WINDOW, DO_REFACTOR)).is_none());
}

fn several(paths: &[&str], to: &str) -> Vec<Argument> {
    let others: Vec<String> = paths[1..].iter().map(ToString::to_string).collect();
    vec![
        Argument::new(PATH, paths[0]),
        Argument::new(OTHERS, others),
        Argument::new(TO, to),
    ]
}

/// `src/user.ts` and `src/main.ts`, which imports it, are in `lib`.
fn both_are_in_lib(project: &TestProject) {
    let user = USER.replace("./deep/x", "../src/deep/x");
    assert_eq!(disk(project, "lib/user.ts"), user);
    assert_eq!(
        disk(project, "lib/main.ts"),
        MAIN,
        "they are together again"
    );
    assert_eq!(
        disk(project, "lib/other.ts"),
        OTHER.replace("../src/user.js", "./user.js")
    );
    assert_eq!(disk(project, "src/user.ts"), "no src/user.ts");
    assert_eq!(disk(project, "src/main.ts"), "no src/main.ts");
}

/// U10: several files go to a directory one after another, and the imports between them and of the others lead there. When
/// one cannot go, none does.
#[test]
fn u10_several_files_move_with_their_imports() {
    let project = project("always")
        .file("src/taken.ts", "1\n")
        .file("lib/taken.ts", "2\n");
    let mut rt = window(&project);
    let taken = several(&["src/user.ts", "src/taken.ts"], "lib/user.ts");
    assert_eq!(ran(&mut rt, MOVE_FILE, taken), Err("editor.exists".into()));
    assert_eq!(disk(&project, "src/user.ts"), USER);
    let to_the_root = several(&["src/deep/x.ts", "lib/other.ts"], "x.ts");
    assert_eq!(ran(&mut rt, MOVE_FILE, to_the_root), Ok(()));
    assert_eq!(disk(&project, "other.ts"), OTHER.replace("../src", "./src"));
    assert_eq!(moved(&mut rt, "other.ts", "lib/other.ts"), Ok(()));
    let one_is_there = several(&["lib/other.ts", "x.ts"], "lib/other.ts");
    assert_eq!(ran(&mut rt, MOVE_FILE, one_is_there), Ok(()));
    assert_eq!(disk(&project, "lib/other.ts"), OTHER, "where it was");
    assert_eq!(moved(&mut rt, "lib/x.ts", "src/deep/x.ts"), Ok(()));

    let both = several(&["src/user.ts", "src/main.ts"], "lib/user.ts");
    assert_eq!(ran(&mut rt, MOVE_FILE, both), Ok(()));
    both_are_in_lib(&project);
}

/// U10: the person is asked about the imports of all of them once.
#[test]
fn u10_a_move_of_several_asks_about_the_imports_once() {
    let project = project("ask");
    let mut rt = window(&project);
    let both = || several(&["src/user.ts", "src/main.ts"], "lib/user.ts");
    assert_eq!(ran(&mut rt, MOVE_FILE, both()), Ok(()));
    settle(&mut rt, 30);
    let detail = element_text(&rt, NAMES_DETAIL_ID).unwrap_or_default();
    let words = "2 files and directories go to lib. Places to change: 4.";
    assert!(detail.contains(words), "{detail}");
    assert!(rt.find(PREVIEW_ID).is_none());
    assert_eq!(disk(&project, "src/user.ts"), USER, "not yet");
    click(&mut rt, UPDATE_ID);
    wait_until(&mut rt, "both went", |_| {
        project.root().join("lib/main.ts").exists() && !project.root().join("src/main.ts").exists()
    });
    let file = project.root().join("lib/main.ts");
    wait_until(&mut rt, "the import is changed", |_| {
        fs::read_to_string(&file).is_ok_and(|text| text == MAIN)
    });
    both_are_in_lib(&project);
}

/// U10: the dialog Move of several: its words count them, one that cannot go is named, and there is no preview.
#[test]
fn u10_the_dialog_moves_several_files() {
    let project = project("always").file("lib/main.ts", "2\n");
    let mut rt = window(&project);
    let mut args = several(&["src/user.ts", "src/main.ts"], "");
    args.pop();
    assert_eq!(ran(&mut rt, MOVE, args), Ok(()));
    settle(&mut rt, 30);
    let dialog = element_text(&rt, DIALOG).unwrap_or_default();
    assert!(
        dialog.contains("Move 2 files and directories to the directory:"),
        "{dialog}"
    );
    assert!(rt.find(PREVIEW_ID).is_none());
    press_keys(&mut rt, "cmd-a");
    type_text(&mut rt, "lib");
    click(&mut rt, REFACTOR_ID);
    wait_until(&mut rt, "why they do not go", |s| {
        let dialog = &s.editor.parts.refactor.dialog;
        matches!(dialog, Some(asked::Dialog::WhereTo(dialog)) if dialog.error.is_some())
    });
    let error = element_text(&rt, ERROR_ID).unwrap_or_default();
    assert!(error.contains("main.ts: The directory has"), "{error}");
    assert_eq!(disk(&project, "src/user.ts"), USER);

    fs::remove_file(project.root().join("lib/main.ts")).unwrap();
    click(&mut rt, REFACTOR_ID);
    let file = project.root().join("lib/main.ts");
    wait_until(&mut rt, "both went", |_| {
        fs::read_to_string(&file).is_ok_and(|text| text == MAIN)
    });
    both_are_in_lib(&project);
}
