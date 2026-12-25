//! Inline (N48, NV-148): the texts have `‸` where the caret is.

use super::*;
use crate::{
    editor::{
        refactor::{choice::choice_key, code::Named},
        tests::{open, window},
    },
    testing::{TestProject, click, press_keys, settle, wait_until},
};

fn read(marked: &str) -> (Code, usize) {
    let caret = marked.find('‸').expect("a caret");
    let text = marked.replace('‸', "");
    (Code::read("typescript", text.into()).unwrap(), caret)
}

fn drafted(marked: &str, is_all: bool) -> Result<String, Refused> {
    let (code, caret) = read(marked);
    let subject = subject(&code, caret)?;
    let here = || vec![subject.here.expect("the caret is in a usage")];
    let places = if is_all {
        subject.usages.clone()
    } else {
        here()
    };
    let Named { edits, .. } = subject.drafted(&code, &places, "  ")?.named("");
    let mut text = code.text.to_string();
    let mut last = usize::MAX;
    for (range, new) in edits.iter().rev() {
        assert!(range.end <= last, "the edits are apart: {marked}");
        last = range.start;
        text.replace_range(range.clone(), new);
    }
    Ok(text)
}

fn all(marked: &str) -> String {
    drafted(marked, true).unwrap_or_else(|refused| panic!("{refused:?}: {marked}"))
}

fn refused(marked: &str) -> Refused {
    drafted(marked, true).expect_err(marked)
}

#[test]
fn n48_nv148_a_variable_becomes_its_value() {
    for (marked, expected) in [
        (
            "const ‸a = b + 1;\nf(a * 2, a);\n",
            "f((b + 1) * 2, b + 1);\n",
        ),
        ("const a = b;\n\nf(‸a);\n", "f(b);\n"),
        (
            "const a = 1, ‸b = 2, c = 3;\nf(b);\n",
            "const a = 1, c = 3;\nf(2);\n",
        ),
        (
            "const ‸a = [1];\nf({ a, b: a });\n",
            "f({ a: [1], b: [1] });\n",
        ),
        ("const ‸a = (b, c);\nf(a);\n", "f((b, c));\n"),
        // What it exports stays for the others.
        (
            "export const ‸a = 1;\nf(a);\n",
            "export const a = 1;\nf(1);\n",
        ),
        (
            "const ‸a = 1;\nf(a);\nexport { a };\n",
            "const a = 1;\nf(1);\nexport { a };\n",
        ),
        // A function that is said without a call is a value too.
        ("const ‸a = () => 1;\nf(a);\n", "f(() => 1);\n"),
        (
            "function f() {\n  const ‸a = {\n    b: 1,\n  };\n  if (c) {\n    g(a);\n  }\n}\n",
            "function f() {\n  if (c) {\n    g({\n      b: 1,\n    });\n  }\n}\n",
        ),
    ] {
        assert_eq!(all(marked), expected);
    }
    let one = "const a = 1;\nf(a, ‸a);\n";
    assert_eq!(drafted(one, false).unwrap(), "const a = 1;\nf(a, 1);\n");
}

#[test]
fn n48_nv148_a_variable_that_cannot_be_its_value() {
    let name = |word: &str| word.to_owned();
    for (marked, expected) in [
        (
            "let ‸a = 1;\na = 2;\nf(a);\n",
            Refused::IsChanged(name("a")),
        ),
        ("let ‸a;\nf(a);\n", Refused::HasNoValue(name("a"))),
        ("const { ‸a } = b;\nf(a);\n", Refused::NothingToInline),
        ("function f(‸a) { return a; }\n", Refused::NothingToInline),
        ("import { ‸a } from 'b';\nf(a);\n", Refused::NothingToInline),
        (
            "const ‸a = b;\nfunction f(b) { return a; }\n",
            Refused::IsAnotherThere(name("b")),
        ),
        (
            "const ‸a = 1;\nlet b: typeof a;\n",
            Refused::NeedsAName(name("a")),
        ),
    ] {
        assert_eq!(refused(marked), expected, "{marked}");
    }
}

#[test]
fn n48_nv148_a_function_with_only_a_value() {
    for (marked, expected) in [
        (
            "function ‸add(a, b) {\n  return a + b;\n}\n\nf(add(1, 2) * 3);\n",
            "f((1 + 2) * 3);\n",
        ),
        (
            "const ‸twice = (a) => a * 2;\nf(twice(b + 1));\n",
            "f((b + 1) * 2);\n",
        ),
        // Said twice: what is no word is made once.
        (
            "const ‸twice = (a) => a + a;\nf(twice(g()));\n",
            "const a = g();\nf(a + a);\n",
        ),
        (
            "const ‸twice = (a) => a + a;\nf(twice(b));\n",
            "f(b + b);\n",
        ),
        // The name is taken at the call.
        (
            "const ‸twice = (a) => a + a;\nconst a = 1;\nf(twice(g()));\n",
            "const a = 1;\nconst a1 = g();\nf(a1 + a1);\n",
        ),
        (
            "function ‸f(a, b = 2) { return a + b; }\ng(f(1));\n",
            "g(1 + 2);\n",
        ),
        (
            "function ‸f(a?) { return a; }\ng(f());\n",
            "g(undefined);\n",
        ),
        ("const ‸f = (a) => a + 1;\ng(f(f(1)));\n", "g(1 + 1 + 1);\n"),
        (
            "const ‸f = (...a) => a.length;\ng(f(1, 2));\n",
            "const a = [1, 2];\ng(a.length);\n",
        ),
        (
            "async function ‸f() { return g(); }\nasync function h() { return 1 + (await f()); }\n",
            "async function h() { return 1 + (await g()); }\n",
        ),
        // A function made at the call has the variable, not the value that it had.
        (
            "const ‸f = (a) => () => a;\nlet b = 1;\ng(f(b));\nb = 2;\n",
            "let b = 1;\nconst a = b;\ng(() => a);\nb = 2;\n",
        ),
        // Nor does it make the value anew with each call.
        (
            "const ‸f = (a) => () => a;\ng(f(b + 1));\n",
            "const a = b + 1;\ng(() => a);\n",
        ),
    ] {
        assert_eq!(all(marked), expected);
    }
}

#[test]
fn n48_nv148_a_function_with_statements() {
    for (marked, expected) in [
        // The call is a statement.
        (
            "function ‸f(a) {\n  // Why.\n  g(a);\n  h();\n}\n\nif (b) {\n  f(1);\n}\n",
            "if (b) {\n  // Why.\n  g(1);\n  h();\n}\n",
        ),
        (
            "function ‸f() {\n  g();\n  h();\n}\n\nif (b) f();\n",
            "if (b) {\n  g();\n  h();\n}\n",
        ),
        // One simple statement needs no braces; a declaration and an `if`, whose `else` would be another one, do.
        (
            "function ‸f() {\n  g();\n}\n\nif (b) f();\n",
            "if (b) g();\n",
        ),
        (
            "function ‸f(a) {}\n\nif (b) f(g());\n",
            "if (b) {\n  const a = g();\n}\n",
        ),
        (
            "function ‸f() {\n  if (a) {\n    g();\n  }\n}\n\nif (b) f();\nelse h();\n",
            "if (b) {\n  if (a) {\n    g();\n  }\n}\nelse h();\n",
        ),
        ("function ‸f() {}\n\ng();\nf();\nh();\n", "g();\nh();\n"),
        // What it returns is used.
        (
            "function ‸f(a) {\n  const b = a.c;\n  return b + 1;\n}\n\nconst d = f(e);\n",
            "const b = e.c;\nconst d = b + 1;\n",
        ),
        (
            "function ‸f(a) {\n  const b = a.c;\n  return { b };\n}\n\nconst b = f(e);\n",
            "const b1 = e.c;\nconst b = { b: b1 };\n",
        ),
        // A call that is returned may return in the middle.
        (
            "function ‸f(a) {\n  if (a) {\n    return 1;\n  }\n  return 2;\n}\n\nfunction g(b) {\n  return f(b);\n}\n",
            "function g(b) {\n  if (b) {\n    return 1;\n  }\n  return 2;\n}\n",
        ),
        (
            "function ‸f(a) {\n  if (a) return;\n  h();\n}\n\nfunction g(b) {\n  if (b) {\n    return f(b);\n  }\n  k();\n}\n",
            "function g(b) {\n  if (b) {\n    if (b) return;\n    h();\n    return;\n  }\n  k();\n}\n",
        ),
        // The parameter gets another value.
        (
            "function ‸f(a) {\n  a += 1;\n  return a;\n}\n\nconst d = f(1);\n",
            "let a = 1;\na += 1;\nconst d = a;\n",
        ),
        (
            "function ‸f({ a, b }) {\n  return a + b;\n}\n\nconst a = f(c);\n",
            "const { a: a1, b } = c;\nconst a = a1 + b;\n",
        ),
    ] {
        assert_eq!(all(marked), expected);
    }
}

#[test]
fn n48_nv148_a_function_that_cannot_stand_there() {
    let another = |word: &str| Refused::IsAnotherThere(word.to_owned());
    for (marked, expected) in [
        (
            "function ‸f() { return 1; }\ng(f);\n",
            Refused::IsNotCalled(2),
        ),
        (
            "function ‸f() { return f(); }\nf();\n",
            Refused::CallsItself,
        ),
        (
            "function ‸f(a) { if (a) return 1; return 2; }\ng(f(1));\n",
            Refused::ReturnsInTheMiddle,
        ),
        (
            "function ‸f() { g(); return 1; }\nh(a && f());\n",
            Refused::IsInAnExpression,
        ),
        (
            "function ‸f() { g(); return 1; }\nh(() => f());\n",
            Refused::IsInAnExpression,
        ),
        ("function ‸f() { return this.a; }\nf();\n", another("this")),
        (
            "const a = 1;\nfunction ‸f() { return a; }\nfunction g(a) { return f(); }\n",
            another("a"),
        ),
        (
            "async function ‸f() { g(); }\nf();\n",
            Refused::IsNotAwaited,
        ),
        (
            "function ‸f(...a) { g(a); }\nf(...b);\n",
            Refused::TakesTheRest,
        ),
        (
            "function ‸f(a = 1) { return a; }\ng(f(b));\n",
            Refused::HasADefault("a".to_owned()),
        ),
        (
            "function* ‸f() { yield 1; }\nf();\n",
            Refused::NothingToInline,
        ),
        ("‸1;\n", Refused::NothingToInline),
    ] {
        assert_eq!(refused(marked), expected, "{marked}");
    }
}

#[test]
fn n48_nv148_a_method_stands_where_this_calls_it() {
    let class = "class A {\n  private ‸b(c) {\n    return this.d + c;\n  }\n\n  e() {\n    return this.b(1);\n  }\n}\n";
    assert_eq!(
        all(class),
        "class A {\n  e() {\n    return this.d + 1;\n  }\n}\n"
    );
    // Others may call it.
    let public = class.replace("private ", "");
    assert!(all(&public).contains("  b(c) {"), "it stays");
    assert!(all(&public).contains("return this.d + 1;"));
    let of_another = class.replace("  e() {", "  f(g: A) { g.b(2); }\n\n  e() {");
    assert!(all(&of_another).contains("private b(c)"), "it stays");
    assert_eq!(
        refused(&class.replace("return this.b(1)", "return () => this.b")),
        Refused::IsNotCalled(7)
    );
    let getter = "class A {\n  get ‸b() { return 1; }\n  c() { return this.b(); }\n}\n";
    assert_eq!(refused(getter), Refused::NothingToInline);
}

fn with_code(marked: &str) -> (TestProject, rune::Runtime<State>) {
    let caret = marked.find('‸').expect("a caret");
    let project = TestProject::new().file("a.ts", &marked.replace('‸', ""));
    let mut rt = window(&project);
    open(&mut rt, "a.ts");
    rt.update(|s, _| {
        let id = s.editor.front.unwrap();
        s.editor.tab_mut(id).unwrap().edit.set_caret(caret);
        s.editor.touched();
    });
    settle(&mut rt, 2);
    (project, rt)
}

fn front_text(rt: &rune::Runtime<State>) -> String {
    let front = rt.state.editor.front();
    front.map(|tab| tab.edit.text.clone()).unwrap_or_default()
}

/// NV-148: the key at one of several usages asks which are meant; in the declaration all of them are. One undo.
#[test]
fn n48_nv148_the_key_asks_at_a_usage() {
    let marked = "const a = 1;\nf(a, ‸a);\n";
    let (_project, mut rt) = with_code(marked);
    press_keys(&mut rt, "alt-cmd-n");
    let is_open = |s: &State| s.editor.parts.refactor.choice.is_some();
    wait_until(&mut rt, "the list", is_open);
    settle(&mut rt, 1);
    let choice = rt.state.editor.parts.refactor.choice.as_ref().unwrap();
    let labels: Vec<&str> = choice.rows().iter().map(|row| row.label.as_str()).collect();
    assert_eq!(
        labels,
        [
            "Inline all (2) and remove the declaration",
            "Inline this one only, keep the declaration"
        ]
    );
    click(&mut rt, &choice_key(1));
    let until_text = |rt: &mut rune::Runtime<State>, expected: &str| {
        wait_until(rt, "the text", |s| {
            s.editor
                .front()
                .is_some_and(|tab| tab.edit.text == expected)
        });
        settle(rt, 2);
    };
    until_text(&mut rt, "const a = 1;\nf(a, 1);\n");
    press_keys(&mut rt, "cmd-z");
    until_text(&mut rt, &marked.replace('‸', ""));

    let (_project, mut rt) = with_code("const ‸a = 1;\nf(a, a);\n");
    press_keys(&mut rt, "alt-cmd-n");
    until_text(&mut rt, "f(1, 1);\n");
    assert!(!is_open(&rt.state), "nothing to ask");
}

/// What is not done is said, and nothing changes.
#[test]
fn n48_what_cannot_be_inlined_is_said() {
    for (marked, said) in [
        ("let ‸a = 1;\na = 2;\n", "a gets another value later"),
        ("const ‸a = 1;\n", "Nothing in this file uses a"),
        (
            "‸f();\n",
            "Put the caret on a variable, a function or a method that this file declares",
        ),
    ] {
        let (_project, mut rt) = with_code(marked);
        press_keys(&mut rt, "alt-cmd-n");
        wait_until(&mut rt, said, |s| {
            s.editor.language.tools.note() == Some(said)
        });
        assert_eq!(front_text(&rt), marked.replace('‸', ""));
    }
}
