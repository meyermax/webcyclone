//! The refactorings of the code at the caret in the window (docs/decisions/0187): the keys, the lists, the name in place.
//! What the text is after each of them is tested by the modules that make the edits.

use rune::{Key, KeyEvent, Mods, Runtime};

use super::{
    choice::{CHOICE, choice_key, highlights},
    in_place::{WORDS, Word, word_key},
    introduce::VARIABLE,
};
use crate::{
    editor::tests::{done, front_text, open, typed, until_text, window},
    testing::{TestProject, click, press_keys, select, settle, wait_until},
    window::State,
};

const CODE: &str =
    "function f(user) {\n  log(user.name + 1);\n  user.name = 2;\n  return user.name;\n}\n";

/// A window with `code` in front; what is between the `|` is selected.
fn with_code(path: &str, marked: &str) -> (TestProject, Runtime<State>) {
    let start = marked.find('|').expect("a caret");
    let end = marked.rfind('|').expect("a caret");
    let end = if end > start { end - 1 } else { start };
    let project = TestProject::new().file(path, &marked.replace('|', ""));
    let mut rt = window(&project);
    open(&mut rt, path);
    select(&mut rt, start..end);
    settle(&mut rt, 2);
    (project, rt)
}

fn press(rt: &mut Runtime<State>, key: Key, mods: Mods) {
    rt.key(KeyEvent { key, mods });
    settle(rt, 2);
}

fn plain(rt: &mut Runtime<State>, key: Key) {
    press(rt, key, Mods::NONE);
}

fn shift_tab(rt: &mut Runtime<State>) {
    let shift = Mods {
        shift: true,
        ..Mods::NONE
    };
    press(rt, Key::Tab, shift);
}

/// The lines of the open list, the chosen one with a `>`.
fn lines(rt: &Runtime<State>) -> Vec<String> {
    let choice = rt.state.editor.parts.refactor.choice.as_ref();
    let rows = choice.into_iter().flat_map(|choice| {
        let rows = choice.rows().iter().enumerate();
        rows.map(|(at, row)| match at == choice.at() {
            true => format!("> {}", row.label),
            false => row.label.clone(),
        })
    });
    rows.collect()
}

/// What is selected at every caret of the text in front.
fn selected(rt: &Runtime<State>) -> Vec<String> {
    let edit = &rt.state.editor.front().expect("a tab").edit;
    let carets = edit.carets().into_iter();
    let ranges = carets.map(|it| it.anchor.min(it.focus)..it.anchor.max(it.focus));
    ranges.map(|range| edit.text[range].to_owned()).collect()
}

fn note(rt: &Runtime<State>) -> String {
    let note = rt.state.editor.language.tools.note();
    note.unwrap_or_default().to_owned()
}

/// NV-142: the key asks which expression around the caret and how many of its occurrences, the name is typed in all of its
/// places at once, Enter leaves the caret behind the expression.
#[test]
fn n18_nv142_the_key_asks_then_the_name_is_typed_in_its_places() {
    let (_project, mut rt) = with_code("a.ts", &CODE.replacen("user.name", "user.na|me", 1));
    press_keys(&mut rt, "alt-cmd-v");
    wait_until(&mut rt, "the list of the expressions", |s| {
        s.editor.parts.refactor.choice.is_some()
    });
    settle(&mut rt, 1);
    assert!(rt.find(CHOICE).is_some(), "the list is at the caret");
    assert_eq!(
        lines(&rt),
        ["> user.name", "user.name + 1", "log(user.name + 1)"]
    );
    typed(&mut rt, "x");
    assert_eq!(front_text(&rt), CODE, "the keys are the list's");
    plain(&mut rt, Key::Enter);
    assert_eq!(
        lines(&rt),
        [
            "> Replace this occurrence only",
            "Replace all 2 occurrences"
        ]
    );
    let marked = |rt: &Runtime<State>| {
        let tab = rt.state.editor.front().unwrap();
        highlights(&rt.state, tab).len()
    };
    assert_eq!(marked(&rt), 1);
    plain(&mut rt, Key::Down);
    assert_eq!(
        marked(&rt),
        2,
        "the one that gets a value is not among them"
    );
    plain(&mut rt, Key::Enter);
    let with = |name: &str| {
        format!(
            "function f(user) {{\n  const {name} = user.name;\n  log({name} + 1);\n  user.name = 2;\n  return {name};\n}}\n"
        )
    };
    assert_eq!(front_text(&rt), with("name"));
    assert_eq!(selected(&rt), ["name"; 3]);
    typed(&mut rt, "title");
    settle(&mut rt, 1);
    assert_eq!(front_text(&rt), with("title"));
    plain(&mut rt, Key::Enter);
    assert_eq!(front_text(&rt), with("title"), "Enter is no new line");
    let edit = &rt.state.editor.front().unwrap().edit;
    assert_eq!(edit.carets().len(), 1);
    assert!(
        edit.text[..edit.focus].ends_with("log(title"),
        "the caret goes on where it was"
    );
    assert!(rt.find(WORDS).is_none());
}

/// A selected expression is not asked about, and one step of undo has the text of before.
#[test]
fn n18_the_selected_expression_is_one_step_of_undo() {
    let code = "log(|a.b| + 1);\n";
    let (_project, mut rt) = with_code("a.ts", code);
    done(&mut rt, VARIABLE);
    assert_eq!(front_text(&rt), "const b = a.b;\nlog(b + 1);\n");
    press_keys(&mut rt, "cmd-z");
    until_text(&mut rt, &code.replace('|', ""));
}

/// Escape takes back what the refactoring did, with the name that is typed already.
#[test]
fn n18_escape_takes_the_refactoring_back() {
    let code = "log(|a.b| + 1);\n";
    let (_project, mut rt) = with_code("a.ts", code);
    done(&mut rt, VARIABLE);
    typed(&mut rt, "long");
    settle(&mut rt, 1);
    assert_eq!(front_text(&rt), "const long = a.b;\nlog(long + 1);\n");
    // The first one may close the list of the completion.
    plain(&mut rt, Key::Escape);
    if front_text(&rt).contains("long") {
        plain(&mut rt, Key::Escape);
    }
    assert_eq!(front_text(&rt), code.replace('|', ""));
    assert_eq!(selected(&rt), ["a.b"]);
}

/// NV-142: Shift+Tab and a press change `const` into `let` and back while the name is typed; the next variable is
/// declared as the last one was.
#[test]
fn n18_nv142_the_word_is_const_or_let() {
    let (_project, mut rt) = with_code("a.ts", "log(|a.b|);\n");
    done(&mut rt, VARIABLE);
    shift_tab(&mut rt);
    assert_eq!(front_text(&rt), "let b = a.b;\nlog(b);\n");
    assert_eq!(selected(&rt), ["b", "b"]);
    typed(&mut rt, "c");
    settle(&mut rt, 1);
    click(&mut rt, &word_key(Word::Const));
    settle(&mut rt, 1);
    assert_eq!(front_text(&rt), "const c = a.b;\nlog(c);\n");
    typed(&mut rt, "d");
    settle(&mut rt, 1);
    assert_eq!(front_text(&rt), "const cd = a.b;\nlog(cd);\n");
    shift_tab(&mut rt);
    plain(&mut rt, Key::Enter);
    let at = front_text(&rt).find("a.b").unwrap();
    select(&mut rt, at..at + 3);
    settle(&mut rt, 1);
    done(&mut rt, VARIABLE);
    assert!(
        front_text(&rt).starts_with("let b = a.b;\nlet cd = b;\n"),
        "{}",
        front_text(&rt)
    );
}

/// The list goes with Escape and when the caret goes elsewhere; a press on a line chooses it.
#[test]
fn n18_the_list_goes_when_the_caret_does() {
    let (_project, mut rt) = with_code("a.ts", "log(a|.b);\n");
    let is_open = |rt: &Runtime<State>| rt.find(CHOICE).is_some();
    done(&mut rt, VARIABLE);
    assert!(is_open(&rt));
    plain(&mut rt, Key::Escape);
    assert!(!is_open(&rt));
    done(&mut rt, VARIABLE);
    select(&mut rt, 0..0);
    settle(&mut rt, 2);
    assert!(!is_open(&rt));
    assert_eq!(front_text(&rt), "log(a.b);\n");
    select(&mut rt, 5..5);
    settle(&mut rt, 2);
    done(&mut rt, VARIABLE);
    assert_eq!(lines(&rt), ["> a", "a.b", "log(a.b)"]);
    click(&mut rt, &choice_key(1));
    settle(&mut rt, 1);
    assert_eq!(front_text(&rt), "const b = a.b;\nlog(b);\n");
}

/// What is not done says why, and the text stays.
#[test]
fn n18_what_is_not_done_says_why() {
    for (path, code, why) in [
        ("a.ts", "a + |b + c|;\n", "not one whole expression"),
        ("a.ts", "|\nimport 'a';\n", "no expression at the caret"),
        ("a.ts", "for (let i = 0; |i < 1|; i++) {}\n", "uses i"),
        ("a.json", "{ \"a\": |1| }\n", "TypeScript and JavaScript"),
    ] {
        let (_project, mut rt) = with_code(path, code);
        done(&mut rt, VARIABLE);
        assert!(note(&rt).contains(why), "{code}: {}", note(&rt));
        assert_eq!(front_text(&rt), code.replace('|', ""));
    }
}
