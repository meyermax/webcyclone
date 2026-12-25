//! The bookmarks in the window (N39, NV-92, NV-93, NV-94, docs/decisions/0185).

use rune::Runtime;
use webcyclone_core::api::commands::Argument;

use super::{margin::mark_key, plugin, signs};
use crate::{
    editor::{
        self,
        code_view::stripe::{Kind, marks},
        tests::{front_text, open, window},
    },
    testing::{TestProject, click, press_keys, settle, type_text, wait_until},
    window::{Done, State},
};

const TEXT: &str = "one\ntwo\nthree\nfour\nfive\n";

fn project() -> TestProject {
    TestProject::new().file("a.ts", TEXT).file("b.ts", TEXT)
}

fn run(rt: &mut Runtime<State>, command: &str, args: &[(&str, &str)]) {
    let args = args
        .iter()
        .map(|(name, value)| Argument::new(*name, *value));
    let args: Vec<Argument> = args.collect();
    let command = command.to_owned();
    rt.update(move |s, tx| {
        let done = editor::run(s, &command, args, tx);
        assert!(matches!(done, Done::Did(Ok(()))), "{command}");
    });
    settle(rt, 2);
}

/// The bookmarks: the file, the line from one, the sign.
fn all(rt: &Runtime<State>) -> Vec<(String, u32, Option<char>)> {
    let bookmarks = rt
        .state
        .project
        .as_ref()
        .unwrap()
        .bookmarks
        .bookmarks
        .lock();
    let all = bookmarks.all();
    all.map(|it| (it.path.clone(), it.line + 1, it.sign))
        .collect()
}

fn at(path: &str, line: u32) -> (String, u32, Option<char>) {
    (path.to_owned(), line, None)
}

/// The caret goes to the start of a line, from one.
fn caret(rt: &mut Runtime<State>, line: usize) {
    rt.update(move |s, _| {
        let tab = s.editor.front_mut().unwrap();
        let start = tab.start_of(line - 1);
        tab.select(start, start);
        editor::take_focus(&mut s.editor);
        s.editor.touched();
    });
    settle(rt, 2);
}

fn caret_line(rt: &Runtime<State>) -> usize {
    rt.state.editor.front().unwrap().caret_line + 1
}

/// NV-92: the command marks the line of the caret; the mark stands in the place of its number and on the stripe; a press
/// on it takes it off. The line that goes down takes its bookmark along.
#[test]
fn n39_nv92_a_marked_line_has_its_mark() {
    let project = project();
    let mut rt = window(&project);
    open(&mut rt, "a.ts");
    caret(&mut rt, 2);
    run(&mut rt, plugin::TOGGLE, &[]);
    assert_eq!(all(&rt), [at("a.ts", 2)]);
    assert!(rt.find(&mark_key(1)).is_some());
    assert!(rt.find(&mark_key(2)).is_none());
    let on_the_stripe = |rt: &Runtime<State>| {
        let marks = marks(&rt.state, rt.state.editor.front().unwrap());
        let marks = marks.iter().filter(|mark| mark.kind == Kind::Bookmark);
        marks.map(|mark| mark.lines.start).collect::<Vec<_>>()
    };
    assert_eq!(on_the_stripe(&rt), [1]);
    caret(&mut rt, 1);
    type_text(&mut rt, "zero");
    press_keys(&mut rt, "enter");
    settle(&mut rt, 2);
    assert_eq!(front_text(&rt), format!("zero\n{TEXT}"));
    assert_eq!(all(&rt), [at("a.ts", 3)]);
    assert_eq!(on_the_stripe(&rt), [2]);
    click(&mut rt, &mark_key(2));
    assert_eq!(all(&rt), []);
    assert!(rt.find(&mark_key(2)).is_none());
}

/// NV-92: a line that Move Line Down takes to another place keeps its bookmark.
#[test]
fn n39_nv92_a_moved_line_takes_its_bookmark() {
    let project = project();
    let mut rt = window(&project);
    open(&mut rt, "a.ts");
    caret(&mut rt, 2);
    run(&mut rt, plugin::TOGGLE, &[]);
    run(&mut rt, "editor.move-line-down", &[]);
    assert_eq!(front_text(&rt), "one\nthree\ntwo\nfour\nfive\n");
    assert_eq!(all(&rt), [at("a.ts", 3)]);
}

/// NV-92: Next and Previous Line Bookmark go through the bookmarks of the file, around its ends.
#[test]
fn n39_nv92_the_caret_goes_from_bookmark_to_bookmark() {
    let project = project();
    let mut rt = window(&project);
    open(&mut rt, "a.ts");
    for line in [1, 3, 5] {
        caret(&mut rt, line);
        run(&mut rt, plugin::TOGGLE, &[]);
    }
    let mut seen = Vec::new();
    for command in [
        plugin::NEXT,
        plugin::NEXT,
        plugin::PREVIOUS,
        plugin::PREVIOUS,
    ] {
        run(&mut rt, command, &[]);
        seen.push(caret_line(&rt));
    }
    assert_eq!(seen, [1, 3, 1, 5]);
}

/// NV-93: a digit marks the line and goes to it from another file; in the card a letter is chosen by its key or by a
/// press, Escape leaves all as it is, Enter marks without a sign.
#[test]
fn n39_nv93_a_digit_and_a_letter() {
    let project = project();
    let mut rt = window(&project);
    open(&mut rt, "a.ts");
    caret(&mut rt, 3);
    run(&mut rt, "bookmarks.toggle-4", &[]);
    assert_eq!(all(&rt), [("a.ts".into(), 3, Some('4'))]);
    open(&mut rt, "b.ts");
    run(&mut rt, "bookmarks.go-to-7", &[]);
    assert_eq!(rt.state.editor.front().unwrap().name, "b.ts");
    run(&mut rt, "bookmarks.go-to-4", &[]);
    assert_eq!(rt.state.editor.front().unwrap().name, "a.ts");
    assert_eq!(caret_line(&rt), 3);

    let card = |rt: &mut Runtime<State>| {
        run(rt, plugin::TOGGLE_WITH_MNEMONIC, &[]);
        assert!(rt.find(signs::CARD).is_some());
    };
    caret(&mut rt, 5);
    card(&mut rt);
    press_keys(&mut rt, "escape");
    settle(&mut rt, 2);
    assert!(rt.state.editor.parts.bookmarks.signs.is_none());
    assert_eq!(all(&rt).len(), 1);
    card(&mut rt);
    type_text(&mut rt, "q");
    settle(&mut rt, 2);
    assert!(rt.state.editor.parts.bookmarks.signs.is_none());
    let four = ("a.ts".to_owned(), 3, Some('4'));
    assert_eq!(all(&rt), [four.clone(), ("a.ts".into(), 5, Some('Q'))]);
    card(&mut rt);
    click(&mut rt, &signs::sign_key('4'));
    assert_eq!(all(&rt), [at("a.ts", 3), ("a.ts".into(), 5, Some('4'))]);
    assert_eq!(front_text(&rt), TEXT, "nothing is typed into the text");
    caret(&mut rt, 1);
    card(&mut rt);
    press_keys(&mut rt, "enter");
    settle(&mut rt, 2);
    assert_eq!(all(&rt)[2], at("a.ts", 1));
}

/// NV-92: the next run has the bookmarks where they were, and what the person marks before they come stays.
#[test]
fn n39_nv92_the_next_run_has_the_bookmarks() {
    let project = project();
    let mut rt = window(&project);
    open(&mut rt, "a.ts");
    caret(&mut rt, 4);
    run(&mut rt, "bookmarks.toggle-1", &[]);
    let parts = rt.state.project.as_ref().unwrap().bookmarks.clone();
    let kept = || {
        let store = webcyclone_core::api::storage::Store::Project;
        parts.host.storage.get(store, super::kept::KEY.into())
    };
    wait_until(
        &mut rt,
        "the bookmarks are kept",
        |_| matches!(kept(), Ok(Some(text)) if text.contains("a.ts")),
    );
    let text = kept().unwrap().unwrap();
    assert!(!text.contains("four"), "no text of the line: {text}");
    let read = super::kept::read(Some(&text));
    let super::Kept::Read(read) = read else {
        panic!("{text}");
    };
    let signed = read.signed('1').unwrap();
    assert_eq!((signed.path.as_str(), signed.line), ("a.ts", 3));
}
