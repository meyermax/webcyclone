//! A new parameter that goes through the callers, and the calls that follow a signature changed in the text (N49, NV-149).

use std::collections::BTreeMap;

use rune::Runtime;
use webcyclone_core::api::{
    code_insight::{CallDirection, Hierarchy, HierarchyCall, HierarchyItem},
    languages::{Location, SymbolKind, Target},
    text::Range,
};

use super::{
    callers::caller_key,
    calls::Edited,
    change::{Change, Parameter, signature_of},
    changing::{Changed, PASSES_ID, ask, in_a_file, update},
    function_at,
};
use crate::{
    editor::{
        language::{
            sample::Answers,
            tests::{put_caret, text, window_of},
        },
        refactor::{
            code::{Code, Draft},
            form::Form,
            form_view::{ADD_ID, CONFIRM_ID, ERROR_ID, cell_key, field_key},
            intentions::list,
        },
        text::position,
    },
    testing::{TestProject, click, element_text, press_keys, settle, type_text, wait_until},
    window::State,
};

/// The function `f` gets the parameter `d: D`, for which the calls give `0`, and the functions of `through` give it on.
fn through(text: &str, language: &str, through: &[&str]) -> String {
    let code = Code::read(language, text.into()).unwrap();
    let of = |name: &str| {
        let at = text.find(&format!("{name}(")).expect(name);
        function_at(&code, at).unwrap()
    };
    let function = of("f");
    let before = signature_of(&code, &function);
    let mut after = before.clone();
    after.parameters.push(Parameter {
        from: None,
        cells: ["d", if code.is_typed { "D" } else { "" }, ""].map(str::to_owned),
        value: "0".into(),
    });
    let first = Change { before, after };
    let mut changes = vec![(function, first.clone(), None)];
    for name in through {
        let caller = of(name);
        let (change, names) = first.through(&code, &caller);
        changes.push((caller, change, Some(names)));
    }
    let functions = changes.iter().map(|(function, change, names)| {
        let own = code.syntax.range(function.declared.name);
        let word = regex::Regex::new(&format!(r"\b{}\b", code.of(function.declared.name)));
        let word = word.unwrap();
        let said = word.find_iter(text).map(|found| found.range());
        Changed {
            change,
            own: Some(function.node),
            said: said.filter(|range| *range != own).collect(),
            is_a_constructor: false,
            names: names.as_deref(),
        }
    });
    let functions: Vec<Changed> = functions.collect();
    let found = in_a_file(&code, &functions, Edited::default());
    assert!(found.left.is_empty(), "{text}");
    let mut draft = Draft::default();
    for (range, new) in found.edited.edits {
        draft.put(range, new);
    }
    let after = draft.applied(text);
    let read = Code::read(language, after.as_str().into()).unwrap();
    assert!(read.syntax.is_whole(read.syntax.root()), "{after}");
    after
}

#[test]
fn n49_nv149_a_new_parameter_goes_through_a_caller() {
    let code = "\
function f(a: A) {}
function g(b: B, c = 1) {
  f(b);
  return g(f(2), 3);
}
g(f(4));
";
    assert_eq!(
        through(code, "typescript", &["g"]),
        "\
function f(a: A, d: D) {}
function g(b: B, d: D, c = 1) {
  f(b, d);
  return g(f(2, d), d, 3);
}
g(f(4, 0), 0);
"
    );
    assert_eq!(
        through(code, "typescript", &[]),
        "\
function f(a: A, d: D) {}
function g(b: B, c = 1) {
  f(b, 0);
  return g(f(2, 0), 3);
}
g(f(4, 0));
"
    );
}

/// The name is another one where the caller has one like it; a function without a name says what is around it.
#[test]
fn n49_nv149_the_names_that_a_caller_gives_on() {
    assert_eq!(
        through(
            "function f() {}\nfunction g(...d) {\n  d.map(() => f());\n}\nfunction h() {\n  g(1);\n}\n",
            "javascript",
            &["g", "h"]
        ),
        "function f(d) {}\nfunction g(d1, ...d) {\n  d.map(() => f(d1));\n}\nfunction h(d) {\n  g(d, 1);\n}\n"
    );
}

fn location(path: &str, code: &str, word: &str, number: usize) -> Location {
    let (at, word) = code.match_indices(word).nth(number).unwrap();
    Location {
        path: path.into(),
        range: Range::new(position(code, at), position(code, at + word.len())),
    }
}

fn form(s: &State) -> &Form {
    s.editor.parts.refactor.form.as_ref().expect("a dialog")
}

fn type_into(rt: &mut Runtime<State>, key: &str, words: &str) {
    click(rt, key);
    press_keys(rt, "cmd-a");
    type_text(rt, words);
    settle(rt, 2);
}

const CODE: &str = "export function sum(a: number) {}\n";
const OTHER: &str = "\
import { sum } from './a';
export function twice(n: number) {
  sum(n);
}
class B {
  run() {
    twice(2);
  }
}
new B().run();
";

/// A window with the function `sum`, which a file that is not open calls, and the callers as the server says them.
fn window() -> (TestProject, Runtime<State>) {
    let project = TestProject::new()
        .settings("[editor]\nautosave = false\n")
        .file("src/b.ts", OTHER);
    let item = |name: &str, location| HierarchyItem {
        name: name.into(),
        kind: SymbolKind::Function,
        detail: None,
        location,
        data: name.into(),
    };
    let of = |word: &str, number| location("src/b.ts", OTHER, word, number);
    let level = |name: &str, caller, place: Location| {
        let call = HierarchyCall {
            item: caller,
            places: vec![place.range],
        };
        ((name.to_owned(), CallDirection::Incoming), vec![call])
    };
    let mut top = of("import", 0);
    top.range.end = top.range.start;
    let answers = Answers {
        places: vec![(
            Target::Usages,
            vec![
                location("src/a.ts", CODE, "sum", 0),
                of("sum", 0),
                of("sum", 1),
            ],
        )],
        roots: vec![(
            Hierarchy::Calls,
            item("sum", location("src/a.ts", CODE, "sum", 0)),
        )],
        calls: BTreeMap::from([
            level("sum", item("twice", of("twice", 0)), of("sum", 1)),
            level("twice", item("run", of("run", 0)), of("twice", 1)),
            level("run", item("b.ts", top), of("run", 1)),
        ]),
        ..Answers::default()
    };
    let (project, mut rt, _language) = window_of(project, CODE, answers);
    put_caret(&mut rt, CODE.find("sum").unwrap());
    (project, rt)
}

/// The dialog Change Signature gives `sum` a parameter that the callers with these numbers give on.
fn propagated(callers: &[usize]) -> String {
    let (project, mut rt) = window();
    rt.update(|s, _| {
        ask(s).unwrap();
    });
    settle(&mut rt, 2);
    click(&mut rt, ADD_ID);
    settle(&mut rt, 2);
    for (column, words) in ["b", "string", "", "'x'"].into_iter().enumerate() {
        type_into(&mut rt, &cell_key(1, column), words);
    }
    click(&mut rt, PASSES_ID);
    settle(&mut rt, 1);
    click(&mut rt, CONFIRM_ID);
    wait_until(&mut rt, "the callers", |s| {
        let form = s.editor.parts.refactor.form.as_ref();
        form.is_some_and(|form| form.title == "Propagate Parameters")
    });
    settle(&mut rt, 2);
    let labels = form(&rt.state).ticks.iter().map(|tick| tick.label.as_str());
    let labels: Vec<&str> = labels.collect();
    assert_eq!(labels, ["twice  src/b.ts:2", "    B.run  src/b.ts:6"]);
    for at in callers {
        click(&mut rt, &caller_key(*at));
        settle(&mut rt, 1);
    }
    click(&mut rt, CONFIRM_ID);
    let expected = "export function sum(a: number, b: string) {}\n";
    wait_until(&mut rt, "the function", |s| {
        let tab = s.editor.front().expect("a tab");
        tab.edit.text == expected
    });
    let other = || std::fs::read_to_string(project.root().join("src/b.ts")).unwrap();
    wait_until(&mut rt, "the other file", |_| other() != OTHER);
    other()
}

#[test]
fn n49_nv149_the_person_chooses_the_callers_that_give_a_parameter_on() {
    assert_eq!(
        propagated(&[0, 1]),
        "\
import { sum } from './a';
export function twice(n: number, b: string) {
  sum(n, b);
}
class B {
  run(b: string) {
    twice(2, b);
  }
}
new B().run('x');
"
    );
    assert_eq!(
        propagated(&[0]),
        OTHER
            .replace("(n: number)", "(n: number, b: string)")
            .replace("sum(n)", "sum(n, b)")
            .replace("twice(2)", "twice(2, 'x')")
    );
    // A caller of a function that gives nothing on gets nothing.
    assert_eq!(propagated(&[1]), OTHER.replace("sum(n)", "sum(n, 'x')"));
}

/// NV-149: the person writes a parameter into the text; ⌥↩ offers to change the calls, which asks for its value. Then the
/// offer is gone.
#[test]
fn n49_nv149_the_calls_follow_an_edit_of_the_text() {
    let (project, mut rt) = window();
    let offered = |rt: &Runtime<State>| -> Vec<String> {
        let rows = list::asked_at(&rt.state.editor).expect("a caret").rows();
        let titles = rows.into_iter().filter_map(|row| match row {
            list::Row::Command(command) => Some(command.title),
            list::Row::Edits { .. } => None,
        });
        titles.filter(|title| title.contains("Usages")).collect()
    };
    let end = CODE.find(") {}").unwrap();
    put_caret(&mut rt, end);
    assert_eq!(offered(&rt), [""; 0]);
    type_text(&mut rt, ", b: string");
    settle(&mut rt, 2);
    let changed = "export function sum(a: number, b: string) {}\n";
    assert_eq!(text(&rt), changed);
    assert_eq!(offered(&rt), ["Update Usages of 'sum'"]);

    rt.update(|s, _| {
        update(s).unwrap();
    });
    settle(&mut rt, 2);
    assert_eq!(form(&rt.state).fields[0].label, "b: string");
    type_into(&mut rt, &field_key(0), "1, 2");
    click(&mut rt, CONFIRM_ID);
    settle(&mut rt, 2);
    let said = element_text(&rt, ERROR_ID).unwrap_or_default();
    assert!(said.contains("1, 2"), "{said}");
    type_into(&mut rt, &field_key(0), "'x'");
    click(&mut rt, CONFIRM_ID);
    let other = || std::fs::read_to_string(project.root().join("src/b.ts")).unwrap();
    wait_until(&mut rt, "the calls", |_| {
        other() == OTHER.replace("sum(n)", "sum(n, 'x')")
    });
    assert_eq!(text(&rt), changed, "the function has it already");
    settle(&mut rt, 10);
    assert_eq!(offered(&rt), [""; 0]);
    rt.update(|s, _| {
        update(s).unwrap();
    });
    assert!(rt.state.editor.parts.refactor.form.is_none());
}
