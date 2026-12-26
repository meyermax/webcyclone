//! L34, LG-124 (docs/decisions/0212): the selected code is changed where it stands by what the person writes, with a program of
//! the test in the place of Claude Code: the field, the difference, the answers, and the file in the end.

use rune::{Key, Mods, Runtime};
use webcyclone_builtin_agent::inline::{ACCEPT, AGAIN, DISCARD, EDIT_HERE, STOP, WORKS};
use webcyclone_ui::{
    State,
    palettes::Kind,
    testing::{open_file, press_keys, select, wait_until},
};

use crate::git_views::{
    commit::{LONG, until_it_is_over, with_an_agent},
    diff::wait_for_differences,
    kit::{FILE, HEAD, dialog, document, execute, press, type_text, wait_for, window},
};

const TITLE: &str = "Edit the Code Here";
const PROPOSES: &str = "proposes an edit of main.ts";

fn is_told(rt: &Runtime<State>, words: &str) -> bool {
    let project = rt.state.project.as_ref().expect("a project");
    let shown = project.services.notifications.shown("en").into_iter();
    shown
        .map(|shown| shown.text)
        .any(|text| text.contains(words))
}

fn works(rt: &Runtime<State>) -> bool {
    let project = rt.state.project.as_ref().expect("a project");
    let mut items = project.services.status_items.items("en").into_iter();
    items.any(|item| item.id == WORKS)
}

/// The command opens the field with `before` in it; `words` go in its place.
fn ask(rt: &mut Runtime<State>, command: &str, before: &str, words: &str) {
    execute(rt, command, Vec::new());
    dialog(rt, Kind::Prompt, TITLE);
    let open = rt.state.palettes.open.as_ref().expect("the field");
    assert_eq!(open.query.text, before);
    press_keys(rt, "cmd-a");
    type_text(rt, words);
    press(rt, Key::Enter, Mods::NONE);
    wait_until(rt, "the field closes", |s| s.palettes.open.is_none());
}

/// `let b;` of [`FILE`], whose first line the person has changed.
fn select_the_second_line(rt: &mut Runtime<State>) {
    open_file(rt, FILE);
    select(rt, 7..13);
}

/// The program has the code, the file and the request by its input, and its answer is a difference. The file is another one
/// only when the person accepts it, at the place where the code is by then; Undo takes it back.
#[test]
fn l34_lg124_the_selected_code_is_changed_where_it_stands() {
    let (project, agent) = with_an_agent("printf '```ts\\nconst b;\\n```\\n'");
    let mut rt = window(&project);
    select_the_second_line(&mut rt);
    ask(&mut rt, EDIT_HERE, "", "Make it a constant");
    wait_for(&mut rt, "the question", |rt| is_told(rt, PROPOSES));
    // The first line is a change of the person against HEAD, not of the program.
    wait_for_differences(&mut rt, 1);
    let kept = |name: &str| {
        std::fs::read_to_string(agent.path().join(name)).expect("the program has kept it")
    };
    let input = kept("input");
    for words in [
        "Make it a constant",
        FILE,
        "let A;\n",
        "HERElet b;>>>",
        "let c;",
    ] {
        assert!(input.contains(words), "{words}: {input}");
    }
    let arguments = kept("arguments");
    assert!(
        arguments.starts_with("[-p][") && arguments.contains("[--tools][]"),
        "{arguments}"
    );
    assert!(!arguments.contains("Make it"), "{arguments}");
    let before = HEAD.replace("let a;", "let A;");
    assert_eq!(document(&rt, FILE).as_deref(), Some(before.as_str()));

    // The person writes a line over it meanwhile.
    open_file(&mut rt, FILE);
    select(&mut rt, 0..0);
    type_text(&mut rt, "x;");
    press(&mut rt, Key::Enter, Mods::NONE);
    execute(&mut rt, ACCEPT, Vec::new());
    let after = format!("x;\n{}", before.replace("let b;", "const b;"));
    wait_for(&mut rt, "the new code", |rt| {
        document(rt, FILE).as_deref() == Some(after.as_str()) && !is_told(rt, PROPOSES)
    });
    execute(&mut rt, "editor.undo", Vec::new());
    wait_for(&mut rt, "the code before", |rt| {
        document(rt, FILE).is_some_and(|text| text.contains("let b;"))
    });
    // It is answered: a second time does nothing.
    execute(&mut rt, ACCEPT, Vec::new());
    assert!(document(&rt, FILE).is_some_and(|text| text.contains("let b;")));
}

/// Asked again, the program hears the new words and what it proposed before; a discarded proposal changes nothing.
#[test]
fn l34_lg124_the_edit_is_asked_for_again_or_discarded() {
    let (project, agent) = with_an_agent("printf 'const b;'");
    let mut rt = window(&project);
    select_the_second_line(&mut rt);
    ask(&mut rt, EDIT_HERE, "", "Make it a constant");
    wait_for(&mut rt, "the question", |rt| is_told(rt, PROPOSES));
    std::fs::remove_file(agent.path().join("input")).expect("it was there");
    ask(&mut rt, AGAIN, "Make it a constant", "Give it a type");
    wait_for(&mut rt, "the question again", |rt| {
        agent.path().join("input").exists() && is_told(rt, PROPOSES)
    });
    let input = std::fs::read_to_string(agent.path().join("input")).expect("the input");
    assert!(
        input.contains("The request: Give it a type") && input.contains("take it:\n\nconst b;"),
        "{input}"
    );
    execute(&mut rt, DISCARD, Vec::new());
    wait_for(&mut rt, "no question", |rt| !is_told(rt, PROPOSES));
    execute(&mut rt, ACCEPT, Vec::new());
    assert!(document(&rt, FILE).is_some_and(|text| text.contains("let b;")));

    // Of a file with secrets nothing is asked.
    open_file(&mut rt, ".env");
    execute(&mut rt, EDIT_HERE, Vec::new());
    wait_for(&mut rt, "why not", |rt| {
        is_told(rt, "not given to Claude Code")
    });
    assert!(rt.state.palettes.open.is_none());
}

/// What the program could not do is said; the item of the status bar stops one that works.
#[test]
fn l34_lg124_the_program_that_does_not_answer() {
    let (project, _agent) = with_an_agent("echo 'Not logged in' >&2; exit 1");
    let mut rt = window(&project);
    select_the_second_line(&mut rt);
    ask(&mut rt, EDIT_HERE, "", "Make it a constant");
    wait_for(&mut rt, "why", |rt| {
        is_told(rt, "was not written: Not logged in") && !works(rt)
    });
    drop(rt);

    let (project, agent) = with_an_agent(&format!("{LONG}; printf 'const b;'"));
    let mut rt = window(&project);
    select_the_second_line(&mut rt);
    ask(&mut rt, EDIT_HERE, "", "Make it a constant");
    wait_for(&mut rt, "the program has the code", |rt| {
        let number = std::fs::read_to_string(agent.path().join("number"));
        number.is_ok_and(|number| number.ends_with('\n')) && works(rt)
    });
    execute(&mut rt, STOP, Vec::new());
    wait_for(&mut rt, "the end", |rt| !works(rt));
    until_it_is_over(&mut rt, &agent);
    assert!(!is_told(&rt, PROPOSES) && !is_told(&rt, "was not written"));
}
