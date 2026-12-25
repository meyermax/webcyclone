//! Another signature for a function (N49, NV-149): the texts of one file, then the dialog with the calls of the project.

use rune::Runtime;
use webcyclone_core::api::{
    documents::DocumentEdits,
    languages::{Location, RenameCheck, RenameTarget, Target},
    text::{Range, TextEdit},
};

use super::{
    calls::Edited,
    change::{Cells, Change, Fault, Met, Parameter, Signature, bare, signature_of},
    changing::{Changed, ask, in_a_file},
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
            form_view::{ADD_ID, CONFIRM_ID, ERROR_ID, cell_key, field_key, option_key, row_key},
        },
        text::position,
    },
    testing::{
        TestProject, click, element_text, focused, press_keys, settle, type_text, wait_until,
    },
    window::State,
};

fn new(name: &str, of: &str, default: &str, value: &str) -> Parameter {
    Parameter {
        from: None,
        cells: [name, of, default].map(str::to_owned),
        value: value.to_owned(),
    }
}

/// The function whose name is at `‸` gets the signature that `make` makes of its own. Every other place of the file with
/// the name is said by the server. With the places that stay and what the change meets.
fn done(
    marked: &str,
    make: impl Fn(&mut Signature),
) -> Result<(String, Vec<String>, Vec<Met>), Fault> {
    let caret = marked.find('‸').expect("a caret");
    let text = marked.replace('‸', "");
    let code = Code::read("typescript", text.as_str().into()).unwrap();
    let function = function_at(&code, caret).unwrap();
    let before = signature_of(&code, &function);
    let mut after = before.clone();
    make(&mut after);
    let change = Change { before, after };
    change.check(&code)?;
    let own = code.syntax.range(function.declared.name);
    let word = format!(r"\b{}\b", code.of(function.declared.name));
    let found = regex::Regex::new(&word).unwrap();
    let said = found.find_iter(&text).map(|found| found.range());
    let said = said.filter(|range| *range != own).collect();
    let changed = Changed {
        change: &change,
        own: Some(function.node),
        said,
        is_a_constructor: function.is_a_constructor,
        names: None,
    };
    let found = in_a_file(&code, &[changed], Edited::default());
    let mut draft = Draft::default();
    for (range, new) in found.edited.edits {
        draft.put(range, new);
    }
    let left = found.left.into_iter();
    let left = left.map(|(_, range)| text[range].to_owned());
    let met = found.met.into_iter().map(|(_, met)| met);
    Ok((draft.applied(&text), left.collect(), met.collect()))
}

/// The text after a change that meets nothing.
fn after(marked: &str, make: impl Fn(&mut Signature)) -> String {
    let (text, left, met) = done(marked, make).unwrap();
    assert_eq!((left, met), (Vec::new(), Vec::new()), "{marked}");
    let read = Code::read("typescript", text.as_str().into()).unwrap();
    assert!(read.syntax.is_whole(read.syntax.root()), "{text}");
    text
}

#[test]
fn n49_the_name_of_a_parameter() {
    for (cell, name) in [
        ("a", "a"),
        ("a?", "a"),
        ("...rest", "rest"),
        ("private readonly a", "a"),
        ("{ a, b }", ""),
    ] {
        assert_eq!(bare(cell), name);
    }
}

#[test]
fn n49_nv149_the_signature_that_a_function_has() {
    let read = |marked: &str| {
        let caret = marked.find('‸').unwrap();
        let text = marked.replace('‸', "");
        let code = Code::read("typescript", text.as_str().into()).unwrap();
        signature_of(&code, &function_at(&code, caret).unwrap())
    };
    let own = |from: usize, cells: [&str; 3]| Parameter {
        from: Some(from),
        cells: cells.map(str::to_owned) as Cells,
        value: String::new(),
    };
    assert_eq!(
        read("function ‸f(a?: A, { b }: B = {}, ...c: C[]): D {}\n"),
        Signature {
            name: Some("f".into()),
            visibility: None,
            returns: "D".into(),
            parameters: vec![
                own(0, ["a?", "A", ""]),
                own(1, ["{ b }", "B", "{}"]),
                own(2, ["...c", "C[]", ""]),
            ],
        }
    );
    let method = read("class A {\n  protected static ‸b() {}\n}\n");
    assert_eq!(method.visibility.as_deref(), Some("protected"));
    let constructor = read("class A {\n  con‸structor(private a: A) {}\n}\n");
    assert_eq!(constructor.name, None);
    assert_eq!(constructor.visibility.as_deref(), Some(""));
    assert_eq!(constructor.parameters, [own(0, ["private a", "A", ""])]);
}

#[test]
fn n49_nv149_a_parameter_comes_with_a_value_for_the_calls() {
    let code = "function ‸f(a: A) {\n  return a;\n}\nf(x);\nf(f(y));\n";
    assert_eq!(
        after(code, |it| it.parameters.push(new("b", "B", "", "z"))),
        "function f(a: A, b: B) {\n  return a;\n}\nf(x, z);\nf(f(y, z), z);\n"
    );
    // One that may be left out asks nothing of the calls at the end, and has a place before the others.
    assert_eq!(
        after(code, |it| it.parameters.push(new("b", "", "1", ""))),
        "function f(a: A, b = 1) {\n  return a;\n}\nf(x);\nf(f(y));\n"
    );
    assert_eq!(
        after(code, |it| it.parameters.insert(0, new("b?", "B", "", ""))),
        "function f(b?: B, a: A) {\n  return a;\n}\nf(undefined, x);\nf(undefined, f(undefined, y));\n"
    );
    assert_eq!(
        after("const f = ‸a => a;\nf(1);\n", |it| {
            it.parameters.push(new("b", "", "", "2"));
        }),
        "const f = (a, b) => a;\nf(1, 2);\n"
    );
}

/// Without a value a call is not known: it stays, and the person hears of it.
#[test]
fn n49_nv149_a_call_that_is_not_known_stays() {
    let code = "function ‸f(a) {}\nf(1);\nf(...b);\ng(f);\n";
    let push = |it: &mut Signature| it.parameters.push(new("c", "", "", ""));
    let (text, left, _) = done(code, push).unwrap();
    assert_eq!(text, "function f(a, c) {}\nf(1);\nf(...b);\ng(f);\n");
    assert_eq!(left, ["f(1)", "f(...b)", "f"]);
    // Nothing is said when the calls stay as they are.
    let returns = |it: &mut Signature| it.returns = "void".into();
    assert_eq!(
        after("function ‸f(a) {}\ng(f);\n", returns),
        "function f(a): void {}\ng(f);\n"
    );
}

#[test]
fn n49_nv149_parameters_change_their_places_and_go() {
    let code = "function ‸f(\n  // The first.\n  a: A,\n  b = 2,\n  ...c: C[]\n) {}\nf(1, 2, 3, 4);\nf(1);\n";
    assert_eq!(
        after(code, |it| it.parameters.swap(0, 1)),
        "function f(\n  b = 2,\n  // The first.\n  a: A,\n  ...c: C[]\n) {}\nf(2, 1, 3, 4);\nf(undefined, 1);\n"
    );
    assert_eq!(
        after("function ‸f(a, b) {}\nf(1, 2);\n", |it| {
            it.parameters.remove(0);
        }),
        "function f(b) {}\nf(2);\n"
    );
    assert_eq!(
        after("function ‸f(a) {}\nf(1);\n", |it| it.parameters.clear()),
        "function f() {}\nf();\n"
    );
    // One that is still used is said.
    let remove = |it: &mut Signature| {
        it.parameters.remove(0);
    };
    let (_, _, met) = done("function ‸f(a) {\n  return a;\n}\n", remove).unwrap();
    assert_eq!(met, [Met::IsGone("a".into())]);
}

#[test]
fn n49_nv149_a_parameter_gets_another_name() {
    let rename = |at: usize, name: &'static str| {
        move |it: &mut Signature| it.parameters[at].cells[0] = name.to_owned()
    };
    assert_eq!(
        after(
            "function ‸f(a: A, b = a) {\n  return { a, b };\n}\n",
            rename(0, "c")
        ),
        "function f(c: A, b = c) {\n  return { a: c, b };\n}\n"
    );
    // Two that change their names with each other.
    assert_eq!(
        after("function ‸f(a, b) {\n  return a - b;\n}\n", |it| {
            it.parameters[0].cells[0] = "b".into();
            it.parameters[1].cells[0] = "a".into();
        }),
        "function f(b, a) {\n  return b - a;\n}\n"
    );
    let code = "function ‸f(a) {\n  const c = 1;\n  return a + c;\n}\n";
    let (_, _, met) = done(code, rename(0, "c")).unwrap();
    assert!(matches!(met[..], [Met::Clash(..), ..]), "{met:?}");
}

#[test]
fn n49_nv149_what_a_function_returns_and_who_sees_it() {
    let change = |returns: &'static str, word: Option<&'static str>| {
        move |it: &mut Signature| {
            it.returns = returns.to_owned();
            it.visibility = word.map(str::to_owned);
        }
    };
    for (before, returns, word, expected) in [
        ("function ‸f() {}\n", "A", None, "function f(): A {}\n"),
        ("function ‸f(): A {}\n", "", None, "function f() {}\n"),
        (
            "const f = ‸a => a;\n",
            "A",
            None,
            "const f = (a): A => a;\n",
        ),
        (
            "class A {\n  static ‸b() {}\n}\n",
            "",
            Some("private"),
            "class A {\n  private static b() {}\n}\n",
        ),
        (
            "class A {\n  private ‸b(): B {}\n}\n",
            "C",
            Some(""),
            "class A {\n  b(): C {}\n}\n",
        ),
        (
            "class A {\n  @C() public ‸b = () => {};\n}\n",
            "",
            Some("protected"),
            "class A {\n  @C() protected b = () => {};\n}\n",
        ),
    ] {
        assert_eq!(after(before, change(returns, word)), expected);
    }
}

/// The method of an interface and the one that a class overrides get what changed; what they say in another way stays.
#[test]
fn n49_nv149_the_others_in_the_hierarchy_follow() {
    let code = "\
interface I {
  run(a: A): void;
}
class B implements I {
  ‸run(a: A): void {}
}
class C extends B {
  run(own: A): void {
    super.run(own);
  }
}
";
    let change = |it: &mut Signature| {
        it.returns = "R".into();
        it.parameters[0].cells = ["b".into(), "T".into(), String::new()];
        it.parameters.push(new("c", "", "1", ""));
    };
    assert_eq!(
        after(code, change),
        "\
interface I {
  run(b: T, c?): R;
}
class B implements I {
  run(b: T, c = 1): R {}
}
class C extends B {
  run(own: T, c = 1): R {
    super.run(own);
  }
}
"
    );
}

#[test]
fn n49_nv149_a_constructor_has_its_calls() {
    let code = "class A {\n  con‸structor(private a: B) {}\n}\nclass C extends A {\n  constructor() {\n    super(1);\n  }\n}\nnew A(2);\n";
    assert_eq!(
        after(code, |it| it.parameters.push(new("d", "D", "", "3"))),
        "class A {\n  constructor(private a: B, d: D) {}\n}\nclass C extends A {\n  constructor() {\n    super(1, 3);\n  }\n}\nnew A(2, 3);\n"
    );
}

#[test]
fn n49_nv149_what_is_no_signature() {
    let code = "class A {\n  con‸structor(private a: A, b?) {}\n}\n";
    let fault = |make: &dyn Fn(&mut Signature)| done(code, make).unwrap_err();
    let cell = |at: usize, part: usize, text: &'static str| {
        move |it: &mut Signature| it.parameters[at].cells[part] = text.to_owned()
    };
    assert_eq!(fault(&cell(1, 0, "")), Fault::NoName(2));
    assert_eq!(fault(&cell(1, 0, "a")), Fault::Twice("a".into()));
    assert_eq!(fault(&cell(0, 0, "private c")), Fault::IsAField("a".into()));
    assert_eq!(fault(&cell(1, 1, "A | ")), Fault::NotUnderstood);
    assert_eq!(fault(&cell(1, 0, "b c")), Fault::NotUnderstood);
    assert_eq!(
        fault(&|it| it.parameters.insert(0, new("...c", "", "", ""))),
        Fault::RestIsNotLast
    );
    assert_eq!(
        fault(&|it| it.parameters.push(new("c", "", "", "1, 2"))),
        Fault::Value("1, 2".into())
    );
    let named = |name: &'static str| move |it: &mut Signature| it.name = Some(name.to_owned());
    for name in ["", "a b", "class"] {
        assert_eq!(done("function ‸f() {}\n", named(name)), Err(Fault::Name));
    }
}

// The dialog.

fn type_into(rt: &mut Runtime<State>, key: &str, words: &str) {
    click(rt, key);
    press_keys(rt, "cmd-a");
    type_text(rt, words);
    settle(rt, 2);
}

fn is_open(s: &State) -> bool {
    s.editor.parts.refactor.form.is_some()
}

/// The place of the `number`-th `word` of a text, as the server says it.
fn place(path: &str, code: &str, word: &str, number: usize) -> Location {
    let (at, word) = code.match_indices(word).nth(number).unwrap();
    Location {
        path: path.into(),
        range: Range::new(position(code, at), position(code, at + word.len())),
    }
}

/// NV-149: the dialog adds a parameter, moves it before the other one and gives the function a type; the calls of a file
/// that is not open change too, and one Undo takes all of it back.
#[test]
fn n49_nv149_the_dialog_changes_the_calls_of_the_project() {
    let code = "export function sum(a: number) {}\nsum(1);\n";
    let other = "import { sum } from './a';\nsum(3);\n";
    let project = TestProject::new()
        .settings("[editor]\nautosave = false\n")
        .file("src/b.ts", other);
    let places = [
        place("src/a.ts", code, "sum", 0),
        place("src/a.ts", code, "sum", 1),
        place("src/b.ts", other, "sum", 0),
        place("src/b.ts", other, "sum", 1),
    ];
    let answers = Answers {
        places: vec![(Target::Usages, places.into())],
        ..Answers::default()
    };
    let (project, mut rt, _language) = window_of(project, code, answers);
    let on_the_disk = || std::fs::read_to_string(project.root().join("src/b.ts")).unwrap();
    put_caret(&mut rt, code.find("sum").unwrap());
    press_keys(&mut rt, "cmd-f6");
    wait_until(&mut rt, "the dialog", is_open);
    settle(&mut rt, 2);
    type_into(&mut rt, &field_key(1), "void");
    click(&mut rt, ADD_ID);
    settle(&mut rt, 2);
    // Nothing is done while a parameter has no name.
    click(&mut rt, CONFIRM_ID);
    settle(&mut rt, 2);
    let said = element_text(&rt, ERROR_ID).unwrap_or_default();
    assert!(said.contains("Parameter 2 has no name"), "{said}");
    for (column, words) in ["b", "string", "", "'x'"].into_iter().enumerate() {
        type_into(&mut rt, &cell_key(1, column), words);
    }
    // The keys move the row, and the focus goes with it.
    press_keys(&mut rt, "alt-up");
    settle(&mut rt, 2);
    assert_eq!(focused(&mut rt), Some(cell_key(0, 3)));
    click(&mut rt, CONFIRM_ID);
    wait_until(&mut rt, "the function", |s| {
        s.editor.front().is_some_and(|tab| {
            tab.edit.text == "export function sum(b: string, a: number): void {}\nsum('x', 1);\n"
        })
    });
    wait_until(&mut rt, "the other file", |_| {
        on_the_disk() == "import { sum } from './a';\nsum('x', 3);\n"
    });
    assert!(!is_open(&rt.state));
    settle(&mut rt, 2);
    press_keys(&mut rt, "cmd-z");
    wait_until(&mut rt, "the undo", |_| on_the_disk() == other);
    assert_eq!(text(&rt), code);
}

/// The buttons behind a row take it out and move it; a radio button says who sees the method.
#[test]
fn n49_nv149_the_rows_and_the_visibility_have_their_buttons() {
    let code = "class A {\n  run(a, b, c) {}\n}\n";
    let run = place("src/a.ts", code, "run", 0);
    let answers = Answers {
        places: vec![(Target::Usages, vec![run])],
        ..Answers::default()
    };
    let (_project, mut rt, _language) = window_of(TestProject::new(), code, answers);
    put_caret(&mut rt, code.find("run").unwrap());
    rt.update(|s, _| {
        ask(s).unwrap();
    });
    settle(&mut rt, 2);
    click(&mut rt, &row_key("down", 0));
    settle(&mut rt, 2);
    click(&mut rt, &row_key("remove", 2));
    settle(&mut rt, 2);
    click(&mut rt, &option_key(0, 3));
    settle(&mut rt, 2);
    click(&mut rt, CONFIRM_ID);
    wait_until(&mut rt, "the method", |s| {
        s.editor
            .front()
            .is_some_and(|tab| tab.edit.text == "class A {\n  private run(b, a) {}\n}\n")
    });
}

/// The new name is the one of the server's rename, in the same step as the parameters.
#[test]
fn n49_nv149_the_name_changes_with_the_parameters() {
    let code = "export function sum() {}\nsum();\n";
    let places: Vec<Location> = (0..2)
        .map(|number| place("src/a.ts", code, "sum", number))
        .collect();
    let edits = places.iter().map(|place| TextEdit {
        range: place.range,
        new_text: "add".into(),
    });
    let edits = vec![DocumentEdits {
        path: "src/a.ts".into(),
        version: None,
        edits: edits.collect(),
    }];
    let target = RenameTarget {
        range: places[0].range,
        placeholder: "sum".into(),
    };
    let answers = Answers {
        places: vec![(Target::Usages, places)],
        rename_check: Some(RenameCheck::Possible(target)),
        renamed: edits,
        ..Answers::default()
    };
    let (_project, mut rt, _language) = window_of(TestProject::new(), code, answers);
    put_caret(&mut rt, code.find("sum").unwrap());
    rt.update(|s, _| {
        ask(s).unwrap();
    });
    settle(&mut rt, 2);
    type_into(&mut rt, &field_key(0), "add");
    click(&mut rt, ADD_ID);
    settle(&mut rt, 2);
    for (column, words) in [(0, "a"), (3, "1")] {
        type_into(&mut rt, &cell_key(0, column), words);
    }
    click(&mut rt, CONFIRM_ID);
    wait_until(&mut rt, "the function", |s| {
        s.editor
            .front()
            .is_some_and(|tab| tab.edit.text == "export function add(a) {}\nadd(1);\n")
    });
}
