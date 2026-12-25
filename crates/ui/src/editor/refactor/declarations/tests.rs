//! What a file declares moves to another one (N19, NV-150).

use super::*;
use crate::{
    editor::{
        refactor::{
            declarations::taken::is_no_module,
            form_view::{CONFIRM_ID, ERROR_ID, FORM, PREVIEW_ID, field_key},
            preview,
        },
        tests::{open, window},
    },
    testing::{TestProject, click, element_text, press_keys, settle, type_text, wait_until},
};

fn names(names: &[&str]) -> BTreeSet<String> {
    names.iter().map(|name| (*name).to_owned()).collect()
}

fn read(text: &str) -> Code {
    Code::read("typescriptreact", text.into()).expect("a text that is understood")
}

/// `src/a.tsx` and `src/lib/b.ts` after the move.
fn after(from: &str, to: &str, chosen: &[&str]) -> Result<taken::Moved, Stays> {
    let (from, to) = (
        File {
            path: "src/a.tsx",
            language: "typescriptreact",
            text: from,
        },
        File {
            path: "src/lib/b.ts",
            language: "typescript",
            text: to,
        },
    );
    moved(&from, &to, &names(chosen))
}

fn texts(from: &str, to: &str, chosen: &[&str]) -> (String, String) {
    let moved = after(from, to, chosen).unwrap();
    assert_eq!(moved.met, [], "{from}");
    (moved.from, moved.to)
}

#[test]
fn n19_nv150_what_can_move() {
    let code = read(
        "import a from './b';\nexport const c = 1, { d } = a;\nfunction e(f: 1): 1;\nfunction e(f) {}\nexport default function g() {}\ninterface H {}\ntype I = 1;\nenum J {}\n@k class L {}\nlet m = 1;\nc;\n",
    );
    let found = movables(&code).into_iter().map(|movable| {
        let count = movable.statements.len();
        (
            movable.word,
            movable.names.join(" "),
            movable.is_type,
            count,
        )
    });
    let of = |word: &str, names: &str, is_type, count| {
        (word.to_owned(), names.to_owned(), is_type, count)
    };
    assert_eq!(
        found.collect::<Vec<_>>(),
        [
            of("const", "c d", false, 1),
            of("function", "e", false, 2),
            of("interface", "H", true, 1),
            of("type", "I", true, 1),
            of("enum", "J", false, 1),
            of("class", "L", false, 1),
            of("let", "m", false, 1),
        ]
    );
}

#[test]
fn n19_nv150_the_caret_is_in_the_head_of_it() {
    for (marked, expected) in [
        ("export function ‸a() { b(); }\n", Some("a")),
        ("‸export function a() { b(); }\n", Some("a")),
        ("function a() { ‸b(); }\n", None),
        ("class A { ‸b() {} }\n", None),
        ("const a = 1;\nconst ‸b = () => 1;\n", Some("b")),
        ("const b = () => ‸1;\n", None),
        ("import { ‸a } from './b';\n", None),
        ("export default class ‸A {}\n", None),
        ("function f() { const ‸a = 1; }\n", None),
    ] {
        let code = read(&marked.replace('‸', ""));
        let found = movable_at(&code, marked.find('‸').unwrap());
        let found = found.map(|movable| movable.names.join(" "));
        assert_eq!(found.as_deref(), expected, "{marked}");
    }
}

/// The imports it needs go with it; the ones that nothing else uses go away.
#[test]
fn n19_nv150_the_imports_go_with_it() {
    let (from, to) = texts(
        "import { x, y } from './c';\nimport z from 'z';\n\n/** One. */\nexport function a() {\n  return x + z;\n}\n\nexport const b = y + z;\n",
        "export const c = 1;\n",
        &["a"],
    );
    assert_eq!(
        from,
        "import { y } from './c';\nimport z from 'z';\n\nexport const b = y + z;\n"
    );
    assert_eq!(
        to,
        "import { x } from '../c';\nimport z from 'z';\n\nexport const c = 1;\n\n/** One. */\nexport function a() {\n  return x + z;\n}\n"
    );
}

/// Each of the files imports from the other one what it needs, and that is exported. There is no import to take the
/// quotes from.
#[test]
fn n19_nv150_the_two_files_import_from_each_other() {
    let (from, to) = texts(
        "const left = 1;\nfunction a() {\n  return left;\n}\na();\n",
        "",
        &["a"],
    );
    assert_eq!(
        from,
        "import { a } from \"./lib/b\";\n\nexport const left = 1;\na();\n"
    );
    assert_eq!(
        to,
        "import { left } from \"../a\";\n\nexport function a() {\n  return left;\n}\n"
    );
    // Nobody needs it: it is what it was.
    let (from, to) = texts("function a() {}\nb();\n", "", &["a"]);
    assert_eq!(from, "b();\n");
    assert_eq!(to, "function a() {}\n");
}

#[test]
fn n19_nv150_several_go_in_their_order_with_their_signatures() {
    let (from, to) = texts(
        "export function a(b: 1): 1;\nexport function a(b) {}\nconst c = 1;\nexport type D = 1;\nexport { c };\n",
        "e();\n",
        &["D", "c", "a"],
    );
    assert_eq!(from, "");
    assert_eq!(
        to,
        "e();\n\nexport function a(b: 1): 1;\nexport function a(b) {}\n\nexport const c = 1;\n\nexport type D = 1;\n"
    );
    let (from, _) = texts(
        "const a = 1;\nconst b = 2;\nconst c = 3;\nexport { a, b, c };\n",
        "",
        &["a", "c"],
    );
    assert_eq!(from, "const b = 2;\nexport { b };\n");
}

/// The word goes behind the decorators: before them only the new ones take it.
#[test]
fn n19_nv150_a_class_with_decorators_is_exported() {
    let import = "import { one } from './one';\n\n";
    let (from, to) = texts(
        &format!("{import}@one()\nclass A {{}}\nnew A();\n"),
        "",
        &["A"],
    );
    assert_eq!(from, "import { A } from './lib/b';\n\nnew A();\n");
    assert_eq!(
        to,
        "import { one } from '../one';\n\n@one()\nexport class A {}\n"
    );
    // The other way round: what stays has them, or is the default one.
    let left = format!("{import}@one()\nexport class B {{}}\nconst c = 1;\nexport default c;\n");
    let goes = "export function a(b: B) {\n  return c;\n}\n";
    let (from, to) = texts(&(left.clone() + goes), "", &["a"]);
    assert_eq!(from, left);
    assert_eq!(to, format!("import c, {{ B }} from '../a';\n\n{goes}"));
}

#[test]
fn n19_nv150_what_is_in_the_way() {
    let met = |from: &str, to: &str| after(from, to, &["a"]).unwrap().met;
    assert_eq!(
        met("const a = 1;\n", "const a = 2;\n"),
        [Met::Declared("a".into())]
    );
    assert_eq!(
        met("const b = 1;\nconst a = b;\n", "const b = 2;\n"),
        [Met::SaysAnother("b".into())]
    );
    // The same import says the same.
    assert_eq!(
        met(
            "import { b } from './c';\nexport const a = b;\n",
            "import { b } from '../c';\n"
        ),
        []
    );
    assert_eq!(
        met("let a = 1;\na = 2;\n", ""),
        [Met::IsWritten("a".into(), 11..12)]
    );
    assert_eq!(
        met("let b = 1;\nfunction a() { b = 2; }\n", ""),
        [Met::IsWritten("b".into(), 26..27)]
    );
}

#[test]
fn n19_nv150_what_stays() {
    let another = Err(Stays::HasAnotherName("a".into()));
    for (from, to, expected) in [
        ("const a = 1;\nexport { a as b };\n", "", another.clone()),
        ("const a = 1;\nexport default a;\n", "", another),
        (
            "const a = 1;\nmodule.exports = { a };\n",
            "",
            Err(Stays::IsNoModule),
        ),
        ("const a = 1;\n", "exports.b = 1;\n", Err(Stays::IsNoModule)),
    ] {
        let made = after(from, to, &["a"]).map(|_| ());
        assert_eq!(made, expected, "{from}{to}");
    }
    assert!(!is_no_module(&read("module.b = 1;\n")));
    let from = File {
        path: "a.ts",
        language: "typescript",
        text: "const a = 1;\n",
    };
    let into = File {
        path: "b.css",
        language: "css",
        text: "",
    };
    let made = moved(&from, &into, &names(&["a"]));
    assert_eq!(made, Err(Stays::NotUnderstood));
}

/// Another file: the text after it, and what the module is taken for there.
fn imported(
    text: &str,
    chosen: &[&str],
    types: &[&str],
    new: Option<&str>,
) -> (String, Vec<String>) {
    let code = read(text);
    let named = text.match_indices("./a").map(|(at, found)| {
        let new = new.map(str::to_owned);
        (at..at + found.len(), new)
    });
    let named: Vec<_> = named
        .filter(|(range, _)| text[range.end..].starts_with(['\'', '"']))
        .collect();
    let (chosen, types) = (names(chosen), names(types));
    let went = Went {
        names: &chosen,
        types: &types,
    };
    let followed = followed(&code, &named, &went);
    let unsure = followed.unsure.into_iter();
    let unsure = unsure.map(|range| text[range].to_owned());
    (applied(text, followed.edits), unsure.collect())
}

#[test]
fn n19_nv150_the_files_that_import_it() {
    for (before, expected) in [
        // All that is imported went: the module is another one.
        ("import { x } from './a';\n", "import { x } from './b';\n"),
        (
            "import { x as z } from \"./a\"\n",
            "import { x as z } from \"./b\"\n",
        ),
        (
            "import { x, y } from './a';\n",
            "import { y } from './a';\nimport { x } from './b';\n",
        ),
        (
            "import type { y, x } from './a';\n",
            "import type { y } from './a';\nimport type { x } from './b';\n",
        ),
        (
            "import d, { x } from './a';\n",
            "import d from './a';\nimport { x } from './b';\n",
        ),
        // The other file is imported already.
        (
            "import { x, y } from './a';\nimport { z } from './b';\n",
            "import { y } from './a';\nimport { z, x } from './b';\n",
        ),
        (
            "import { x } from './a';\nimport { z } from './b';\n",
            "import { z, x } from './b';\n",
        ),
        (
            "export { x, y as z } from './a';\n",
            "export { y as z } from './a';\nexport { x } from './b';\n",
        ),
        (
            "export * from './a';\n",
            "export * from './a';\nexport { x } from './b';\n",
        ),
        (
            "export * from './a';\nexport * from './b';\n",
            "export * from './a';\nexport * from './b';\n",
        ),
        (
            "type A = import('./a').x;\ntype B = import('./a').y;\n",
            "type A = import('./b').x;\ntype B = import('./a').y;\n",
        ),
        ("import { y } from './a';\n", "import { y } from './a';\n"),
        ("import './a';\n", "import './a';\n"),
    ] {
        let expected = (expected.to_owned(), Vec::new());
        assert_eq!(imported(before, &["x"], &[], Some("./b")), expected);
    }
    // Two of them, one is a type.
    let (after, _) = imported("export * from './a';\n", &["x", "T"], &["T"], Some("./b"));
    assert_eq!(
        after,
        "export * from './a';\nexport type { T } from './b';\nexport { x } from './b';\n"
    );
    let (after, _) = imported(
        "import { x, y, z } from './a';\n",
        &["x", "z"],
        &[],
        Some("./b"),
    );
    assert_eq!(
        after,
        "import { y } from './a';\nimport { x, z } from './b';\n"
    );
}

/// The file they go to imports nothing from itself.
#[test]
fn n19_nv150_the_other_file_does_not_import_them_any_more() {
    let of = |text: &str| imported(text, &["x"], &[], None);
    assert_eq!(
        of("import { x, y } from './a';\nx(y);\n"),
        ("import { y } from './a';\nx(y);\n".to_owned(), Vec::new())
    );
    assert_eq!(
        of("import { x } from './a';\nx();\n"),
        ("x();\n".to_owned(), Vec::new())
    );
    let other = "import { x as z } from './a';\nz();\n";
    assert_eq!(of(other), (other.to_owned(), vec!["x as z".to_owned()]));
}

#[test]
fn n19_nv150_the_places_a_person_has_to_look_at() {
    for (text, expected) in [
        ("import * as a from './a';\na.x();\na.y();\n", vec!["a.x"]),
        ("import * as a from './a';\nb(a);\n", vec!["a"]),
        ("const a = await import('./a');\n", vec!["import('./a')"]),
        (
            "jest.mock('./a', () => ({}));\n",
            vec!["jest.mock('./a', () => ({}))"],
        ),
        (
            "export * as a from './a';\n",
            vec!["export * as a from './a';"],
        ),
    ] {
        let expected: Vec<String> = expected.into_iter().map(str::to_owned).collect();
        let found = imported(text, &["x"], &[], Some("./b"));
        assert_eq!(found, (text.to_owned(), expected));
    }
}

#[test]
fn n19_the_edits_between_two_texts_are_its_lines() {
    let edits = between("a\nb\nc\n", "a\nx\nc\nd\n");
    assert_eq!(edits, [(2..4, "x\n".to_owned()), (6..6, "d\n".to_owned())]);
    for (before, after) in [
        ("", "a\n"),
        ("a", "a\n"),
        ("a\n", ""),
        ("a\nb", "b"),
        ("a", "a"),
    ] {
        assert_eq!(applied(before, between(before, after)), after, "{before:?}");
    }
}

#[test]
fn n19_the_file_that_is_offered() {
    for (path, name, expected) in [
        (
            "src/cart.service.ts",
            "PriceService",
            "src/price.service.ts",
        ),
        ("src/user-card.tsx", "UserName", "src/user-name.tsx"),
        ("utils.ts", "sum", "sum.ts"),
        // It has the name already.
        ("src/sum.ts", "sum", "src/sum.ts"),
    ] {
        assert_eq!(offered(path, name), expected);
    }
}

const CART: &str = "import { tax } from './tax';\n\nexport const rate = 2;\n\nexport function total(a: number) {\n  return tax(a) * rate;\n}\n";
const SHOP: &str = "import { rate, total } from './cart';\ntotal(rate);\n";

fn project() -> TestProject {
    TestProject::new()
        .settings("[editor]\nautosave = false\n")
        .file("src/tax.ts", "export const tax = (a: number) => a;\n")
        .file("src/cart.ts", CART)
        .file("src/shop.ts", SHOP)
}

fn is_open(s: &State) -> bool {
    s.editor.parts.refactor.form.is_some()
}

/// The window with `src/cart.ts` and the dialog about what is at `at`.
fn asked(project: &TestProject, at: &str) -> rune::Runtime<State> {
    let mut rt = window(project);
    open(&mut rt, "src/cart.ts");
    let caret = CART.find(at).unwrap();
    rt.update(|s, _| {
        s.editor.front_mut().unwrap().edit.set_caret(caret);
        s.editor.touched();
    });
    settle(&mut rt, 2);
    press_keys(&mut rt, "f6");
    wait_until(&mut rt, "the dialog", is_open);
    settle(&mut rt, 2);
    rt
}

/// The path in the field of the dialog.
fn typed(rt: &mut rune::Runtime<State>, to: &str) {
    click(rt, &field_key(0));
    press_keys(rt, "cmd-a");
    type_text(rt, to);
    settle(rt, 2);
}

/// From the key to the disk: the file is made with its directory, everybody imports from it, and one Undo brings it all
/// back.
#[test]
fn n19_nv150_a_function_goes_to_a_new_file() {
    let project = project();
    let disk = |path: &str| std::fs::read_to_string(project.root().join(path)).unwrap_or_default();
    let mut rt = asked(&project, "total");
    let field = |s: &State| {
        let form = s.editor.parts.refactor.form.as_ref();
        form.map(|form| form.fields[0].edit.text.clone())
    };
    assert_eq!(field(&rt.state).as_deref(), Some("src/total.ts"));
    let ticks = |s: &State| -> Vec<(String, bool)> {
        let form = s.editor.parts.refactor.form.as_ref().unwrap();
        let ticks = form.ticks.iter();
        ticks.map(|it| (it.label.clone(), it.is_on)).collect()
    };
    assert_eq!(
        ticks(&rt.state),
        [
            ("const rate".to_owned(), false),
            ("function total".to_owned(), true),
            ("Open the other file".to_owned(), true),
        ]
    );
    typed(&mut rt, "src/money/total.ts");
    click(&mut rt, CONFIRM_ID);
    let expected = "import { tax } from '../tax';\nimport { rate } from '../cart';\n\nexport function total(a: number) {\n  return tax(a) * rate;\n}\n";
    wait_until(&mut rt, "the new file in a tab", |s| {
        s.editor
            .front()
            .is_some_and(|tab| tab.name == "src/money/total.ts" && tab.edit.text == expected)
    });
    assert_eq!(disk("src/money/total.ts"), expected);
    assert_eq!(
        disk("src/shop.ts"),
        "import { rate } from './cart';\nimport { total } from './money/total';\ntotal(rate);\n"
    );
    open(&mut rt, "src/cart.ts");
    let text = |s: &State| s.editor.front().map(|tab| tab.edit.text.clone());
    assert_eq!(text(&rt.state).as_deref(), Some("export const rate = 2;\n"));
    press_keys(&mut rt, "cmd-z");
    wait_until(&mut rt, "the undo", |s| text(s).as_deref() == Some(CART));
    wait_until(&mut rt, "the undo of the other file", |_| {
        disk("src/shop.ts") == SHOP
    });
}

/// What the dialog does not take is said in it, and the file is not touched.
#[test]
fn n19_nv150_the_dialog_says_what_is_wrong() {
    let project = project().file("src/old.js", "module.exports = {};\n");
    let mut rt = asked(&project, "rate");
    for (to, words) in [
        ("../a.ts", "in the project"),
        ("src/cart.ts", "another file"),
        ("src/a.css", "a script"),
        ("src/old.js", "module.exports"),
    ] {
        typed(&mut rt, to);
        click(&mut rt, CONFIRM_ID);
        wait_until(&mut rt, "the error", |s| {
            let form = s.editor.parts.refactor.form.as_ref();
            form.is_some_and(|form| {
                let error = form.error.as_ref();
                error.is_some_and(|error| error.contains(words))
            })
        });
        settle(&mut rt, 2);
        assert!(element_text(&rt, ERROR_ID).is_some(), "{to}");
    }
    typed(&mut rt, "src/b.ts");
    click(&mut rt, &member_key(0));
    click(&mut rt, CONFIRM_ID);
    settle(&mut rt, 2);
    let error = element_text(&rt, ERROR_ID).unwrap_or_default();
    assert!(error.contains("Choose what goes"), "{error}");
    assert!(!project.root().join("src/b.ts").exists());
    assert!(element_text(&rt, FORM).is_some());
}

/// Preview shows the places of all the files, and makes no file before Do Refactor.
#[test]
fn n19_nv150_the_preview_makes_nothing() {
    let project = project();
    let mut rt = asked(&project, "total");
    click(&mut rt, PREVIEW_ID);
    wait_until(&mut rt, "the preview", preview::is_shown);
    settle(&mut rt, 2);
    assert!(!project.root().join("src/total.ts").exists());
    press_keys(&mut rt, "escape");
    let run = |s: &mut State| asked::run(&s.editor, asked::DO_REFACTOR, Vec::new());
    rt.update(|s, _| run(s));
    wait_until(&mut rt, "the new file", |_| {
        let text = std::fs::read_to_string(project.root().join("src/total.ts"));
        text.is_ok_and(|text| text.contains("export function total"))
    });
}

/// Where nothing can move F6 is about the file, as before.
#[test]
fn n19_f6_in_a_body_moves_the_file() {
    let project = project();
    let mut rt = window(&project);
    open(&mut rt, "src/cart.ts");
    let caret = CART.find("tax(a)").unwrap();
    rt.update(|s, _| {
        s.editor.front_mut().unwrap().edit.set_caret(caret);
        s.editor.touched();
    });
    settle(&mut rt, 2);
    press_keys(&mut rt, "f6");
    wait_until(&mut rt, "the dialog of the file", |s| {
        s.editor.parts.refactor.dialog.is_some()
    });
    assert!(!is_open(&rt.state));
}
