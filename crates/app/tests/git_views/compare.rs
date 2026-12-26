//! U19, UI-72, UI-162, UI-163, UI-164, ED-55 on Rune (docs/decisions/0193): the files, the clipboard and the pasted texts a
//! person chooses to compare, with the window Project, the editor and the clipboard of the test. No repository is needed.

use rune::{Runtime, clipboard::MemoryClipboard};
use webcyclone_core::api::commands::Argument;
use webcyclone_ui::{
    State,
    palettes::Kind,
    testing::{TestProject, click, open_file, press_keys, select, type_text},
    tool_windows::row_key,
};

use crate::git_views::{
    diff::{differences, wait_for_differences},
    kit::{answer, dialog, document, execute, has, lines, wait_for, window, words},
    support,
};

const TREE: &str = "project-tree.project";

fn project() -> TestProject {
    support::project()
        .settings("[editor]\nautosave = false\n")
        .file("one.ts", "a\nb\nc\n")
        .file("two.ts", "a\nB\nc\n")
        .file("three.ts", "a\nb\nC\n")
}

fn with_clipboard(rt: &mut Runtime<State>) -> MemoryClipboard {
    let clipboard = rune::clipboard::memory();
    rt.use_clipboard(&clipboard);
    clipboard
}

fn title(rt: &Runtime<State>) -> Option<String> {
    let view = rt.state.editor.front_view();
    view.map(|tab| tab.title())
}

#[track_caller]
fn until_title(rt: &mut Runtime<State>, expected: &str) {
    wait_for(rt, expected, |rt| title(rt).as_deref() == Some(expected));
}

/// What the plugin asks the person.
#[track_caller]
fn until_asked(rt: &mut Runtime<State>, expected: &str) {
    wait_for(rt, expected, |rt| {
        let open = rt.state.palettes.open.as_ref();
        let request = open.and_then(|open| open.request.as_ref());
        request.is_some_and(|request| request.described() == expected)
    });
}

/// Another text in the field, and Enter.
fn type_over(rt: &mut Runtime<State>, text: &str) {
    press_keys(rt, "cmd-a");
    type_text(rt, text);
    press_keys(rt, "enter");
}

fn is_said(rt: &Runtime<State>, text: &str) -> bool {
    let project = rt.state.project.as_ref().expect("a project");
    let said = project.services.notifications.history("en").into_iter();
    said.map(|said| said.text).any(|said| said == text)
}

fn headers(rt: &Runtime<State>) -> [String; 2] {
    ["diff-header-old", "diff-header-new"].map(|key| words(rt, key).unwrap_or_default())
}

fn select_in_the_tree(rt: &mut Runtime<State>, path: &str) {
    let key = row_key(TREE, path);
    wait_for(rt, "the row of the file", |rt| has(rt, &key));
    click(rt, &key);
    wait_for(rt, "the row is selected", |rt| {
        rt.state.tool_windows.selected_element(TREE).as_deref() == Some(path)
    });
}

/// UI-72, UI-162: Cmd+D on one file of the window Project asks with which other one: the file in the active editor first,
/// the other open ones after it, or any path, which is asked for again while there is no such file.
#[test]
fn u19_ui72_a_file_of_the_tree_is_compared_with_another_one() {
    let project = project();
    let mut rt = window(&project);
    // The file itself is open too, and is not in its list.
    for path in ["three.ts", "one.ts", "two.ts"] {
        open_file(&mut rt, path);
    }
    select_in_the_tree(&mut rt, "three.ts");
    press_keys(&mut rt, "cmd-d");
    let choices = dialog(&mut rt, Kind::PickList, "Compare With");
    assert_eq!(choices, ["two.ts", "one.ts", "Another File…"]);
    answer(&mut rt, "two.ts");
    until_title(&mut rt, "three.ts vs two.ts");
    wait_for_differences(&mut rt, 1);

    let other = |rt: &mut Runtime<State>| {
        // A second press on the same row soon after the first one would open the file.
        select_in_the_tree(rt, "one.ts");
        select_in_the_tree(rt, "three.ts");
        press_keys(rt, "cmd-d");
        dialog(rt, Kind::PickList, "Compare With");
        type_text(rt, "Another");
        press_keys(rt, "enter");
        until_asked(rt, "ask-text git.file-to-compare \"three.ts\"");
    };
    other(&mut rt);
    for wrong in ["none.ts", "three.ts"] {
        type_over(&mut rt, wrong);
        let again = format!("ask-text git.file-to-compare {wrong:?} error compare.no-such-file");
        until_asked(&mut rt, &again);
    }
    let whole = project.root().canonicalize().unwrap().join("one.ts");
    type_over(&mut rt, whole.to_str().unwrap());
    until_title(&mut rt, "three.ts vs one.ts");
}

/// UI-162: two selected files are the two sides, without a question; more than that are too many. Compare File with Editor
/// takes the active document, never the file itself.
#[test]
fn u19_ui162_the_selected_files_are_the_sides() {
    let project = project();
    let mut rt = window(&project);
    let several = |files: &[&str]| {
        let files: Vec<String> = files.iter().map(|file| (*file).to_owned()).collect();
        vec![
            Argument::new("element", files[0].as_str()),
            Argument::new("elements", files),
        ]
    };
    execute(
        &mut rt,
        "git.compare-selected",
        several(&["one.ts", "two.ts"]),
    );
    until_title(&mut rt, "one.ts vs two.ts");
    wait_for_differences(&mut rt, 1);

    open_file(&mut rt, "one.ts");
    let with_the_editor = |rt: &mut Runtime<State>, file: &str| {
        let file = vec![Argument::new("element", file)];
        execute(rt, "git.compare-with-editor", file);
    };
    with_the_editor(&mut rt, "one.ts");
    let said = "Open another file in the editor to compare with it.";
    wait_for(&mut rt, "what to do", |rt| is_said(rt, said));
    assert_eq!(rt.state.editor.views.len(), 1);
    with_the_editor(&mut rt, "three.ts");
    until_title(&mut rt, "three.ts vs one.ts");
}

/// UI-162: Swap Sides puts the sides in the places of each other. The arrow of a change takes the left side into the right
/// one, so each file can be changed from the other one in the same tab.
#[test]
fn u19_ui162_the_sides_change_their_places() {
    let project = project();
    let mut rt = window(&project);
    for path in ["one.ts", "two.ts"] {
        open_file(&mut rt, path);
    }
    let files = [("old", "one.ts"), ("new", "two.ts")];
    let files = files.map(|(name, file)| Argument::new(name, file));
    execute(&mut rt, "git.compare-files", files.to_vec());
    until_title(&mut rt, "one.ts vs two.ts");
    wait_for_differences(&mut rt, 1);
    click(&mut rt, "git.diff-swap-sides");
    until_title(&mut rt, "two.ts vs one.ts");
    wait_for_differences(&mut rt, 1);
    assert_eq!(
        headers(&rt),
        ["two.ts, read-only, two.ts", "one.ts, one.ts"]
    );
    execute(&mut rt, "git.revert-difference", Vec::new());
    wait_for(&mut rt, "the change is taken", |rt| {
        document(rt, "one.ts").as_deref() == Some("a\nB\nc\n")
    });
    assert_eq!(document(&rt, "two.ts").as_deref(), Some("a\nB\nc\n"));

    // The same files again: the same tab, with the sides as they were asked for.
    execute(&mut rt, "git.compare-files", files.to_vec());
    until_title(&mut rt, "one.ts vs two.ts");
    assert_eq!(rt.state.editor.views.len(), 1);
}

/// ED-55, UI-163: the clipboard at the left, the document at the right, where its changes can be taken; with something
/// selected, that alone. An empty clipboard is said.
#[test]
fn u19_ed55_ui163_the_clipboard_is_compared_with_the_editor() {
    let project = project();
    let mut rt = window(&project);
    let clipboard = with_clipboard(&mut rt);
    open_file(&mut rt, "one.ts");
    let compare = |rt: &mut Runtime<State>| {
        execute(rt, "git.compare-with-clipboard", Vec::new());
    };
    compare(&mut rt);
    wait_for(&mut rt, "there is nothing", |rt| {
        is_said(rt, "The clipboard has no text.")
    });
    assert_eq!(title(&rt), None);

    clipboard.set_text("a\r\nx\r\nc\r\n");
    compare(&mut rt);
    until_title(&mut rt, "Clipboard vs one.ts");
    wait_for_differences(&mut rt, 1);
    assert_eq!(headers(&rt), ["Clipboard, read-only", "one.ts, one.ts"]);
    execute(&mut rt, "git.revert-difference", Vec::new());
    wait_for(&mut rt, "the text of the clipboard", |rt| {
        document(rt, "one.ts").as_deref() == Some("a\nx\nc\n")
    });

    open_file(&mut rt, "one.ts");
    select(&mut rt, 2..3);
    clipboard.set_text("y");
    compare(&mut rt);
    until_title(&mut rt, "Clipboard vs Selection in one.ts");
    wait_for_differences(&mut rt, 1);
    assert_eq!(
        headers(&rt),
        ["Clipboard, read-only", "Selection in one.ts, read-only"]
    );
}

/// UI-164: Open Blank Diff Window takes the texts of the clipboard, the left one first; a press on a header chooses the
/// side. Each tab has its own texts.
#[test]
fn u19_ui164_two_pasted_texts_are_compared() {
    let project = project();
    let mut rt = window(&project);
    let clipboard = with_clipboard(&mut rt);
    let open = |rt: &mut Runtime<State>| execute(rt, "git.open-blank-diff", Vec::new());
    let nothing = "Paste a text into each side to compare them.";
    let paste = |rt: &mut Runtime<State>, text: &str| {
        clipboard.set_text(text);
        press_keys(rt, "cmd-v");
    };
    open(&mut rt);
    until_title(&mut rt, "Blank Diff");
    wait_for(&mut rt, "nothing is pasted", |rt| {
        words(rt, "diff-message").as_deref() == Some(nothing)
    });
    let next = "Pasted Text, the next pasted text goes here";
    assert_eq!(headers(&rt), [next, "Pasted Text"]);
    paste(&mut rt, "a\nb\nc\n");
    wait_for(&mut rt, "the right side is next", |rt| {
        headers(rt) == ["Pasted Text", next]
    });
    paste(&mut rt, "a\nB\nc\nD\n");
    wait_for_differences(&mut rt, 2);

    click(&mut rt, "diff-header-new");
    assert_eq!(headers(&rt), ["Pasted Text", next]);
    paste(&mut rt, "a\nb\nc\nD\n");
    wait_for_differences(&mut rt, 1);

    open(&mut rt);
    wait_for(&mut rt, "another tab", |rt| {
        rt.state.editor.views.len() == 2
    });
    wait_for(&mut rt, "it is empty", |rt| {
        words(rt, "diff-message").as_deref() == Some(nothing) && differences(rt).is_none()
    });
}

/// UI-162, UI-164: three selected files are beside each other in one tab, the middle one the one they are compared with;
/// the tab follows an open document. Four are too many.
#[test]
fn u19_ui162_three_selected_files_are_beside_each_other() {
    let project = project().file("four.ts", "");
    let mut rt = window(&project);
    let select = |rt: &mut Runtime<State>, files: &[&str]| {
        let files: Vec<String> = files.iter().map(|file| (*file).to_owned()).collect();
        let selected = vec![
            Argument::new("element", files[0].as_str()),
            Argument::new("elements", files),
        ];
        execute(rt, "git.compare-selected", selected);
    };
    select(&mut rt, &["one.ts", "two.ts", "three.ts", "four.ts"]);
    wait_for(&mut rt, "too many", |rt| {
        is_said(rt, "Choose two or three files to compare.")
    });
    assert_eq!(title(&rt), None);

    open_file(&mut rt, "one.ts");
    select(&mut rt, &["two.ts", "one.ts", "three.ts"]);
    until_title(&mut rt, "two.ts vs one.ts vs three.ts");
    let count = |rt: &Runtime<State>| words(rt, "three-differences");
    wait_for(&mut rt, "both differ", |rt| {
        count(rt).as_deref() == Some("1 difference")
    });
    open_file(&mut rt, "one.ts");
    type_text(&mut rt, "x");
    let sides = [
        ("left", "two.ts"),
        ("middle", "one.ts"),
        ("right", "three.ts"),
    ];
    let sides = sides.map(|(name, file)| Argument::new(name, file));
    execute(&mut rt, "git.compare-three", sides.into());
    wait_for(&mut rt, "the document as it is typed", |rt| {
        count(rt).as_deref() == Some("1 difference")
            && lines(rt, "three-code-middle")
                .iter()
                .any(|line| line == "xa")
    });
    assert_eq!(rt.state.editor.views.len(), 1);
}

/// UI-164: Three-Side Viewer of a blank difference goes on with the texts there are and waits for the middle one.
#[test]
fn u19_ui164_a_blank_difference_goes_on_with_three_sides() {
    let project = project();
    let mut rt = window(&project);
    let clipboard = with_clipboard(&mut rt);
    execute(&mut rt, "git.open-blank-diff", Vec::new());
    until_title(&mut rt, "Blank Diff");
    for (text, header) in [("l\n", "diff-header-new"), ("r\n", "diff-header-old")] {
        clipboard.set_text(text);
        press_keys(&mut rt, "cmd-v");
        wait_for(&mut rt, text, |rt| {
            words(rt, header).is_some_and(|words| words.contains("goes here"))
        });
    }
    click(&mut rt, "git.diff-three-sides");
    wait_for(&mut rt, "the middle one is next", |rt| {
        words(rt, "three-header-middle").is_some_and(|words| words.contains("goes here"))
    });
    clipboard.set_text("m\n");
    press_keys(&mut rt, "cmd-v");
    let sides = ["left", "middle", "right"].map(|side| format!("three-code-{side}"));
    wait_for(&mut rt, "the three texts", |rt| {
        let texts = sides.each_ref().map(|side| lines(rt, side).concat());
        texts == ["l", "m", "r"]
    });
}
