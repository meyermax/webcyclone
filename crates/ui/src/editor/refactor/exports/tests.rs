//! A default export becomes a named one and back (N48, NV-153): the texts have `‸` where the caret is.

use super::*;
use crate::{
    editor::{
        refactor::code::Draft,
        tests::{open, window},
    },
    testing::{TestProject, click_text, press_keys, settle, wait_until},
};

fn applied(text: &str, edits: Vec<(Range<usize>, String)>) -> String {
    let mut draft = Draft::default();
    for (range, new) in edits {
        draft.put(range, new);
    }
    draft.applied(text)
}

/// The text after it, and the name.
fn exported_from(path: &str, marked: &str) -> Result<(String, String), Refused> {
    let caret = marked.find('‸').expect("a caret");
    let text = marked.replace('‸', "");
    let code = Code::read("typescriptreact", text.as_str().into()).unwrap();
    let export = export_at(&code, caret, path)?;
    Ok((applied(&text, export.edits), export.name))
}

#[test]
fn n48_nv153_a_default_export_gets_a_name() {
    for (before, after, name) in [
        (
            "export default ‸async function f() {}\n",
            "export async function f() {}\n",
            "f",
        ),
        ("export default class ‸A {}\n", "export class A {}\n", "A"),
        // Without a name it is called as its file.
        (
            "export default function‸ (a) {}\n",
            "export function userCard(a) {}\n",
            "userCard",
        ),
        (
            "export default async function* ‸() {}\n",
            "export async function* userCard() {}\n",
            "userCard",
        ),
        (
            "export default ‸class extends B {}\n",
            "export class UserCard extends B {}\n",
            "UserCard",
        ),
        (
            "export default ‸function () { return <a />; }\n",
            "export function UserCard() { return <a />; }\n",
            "UserCard",
        ),
        (
            "const userCard = 1;\nexport default ‸{ userCard };\n",
            "const userCard = 1;\nexport const userCard1 = { userCard };\n",
            "userCard1",
        ),
        (
            "const a = 1;\nexport default ‸a;\n",
            "const a = 1;\nexport { a };\n",
            "a",
        ),
        (
            "interface A {}\nexport default ‸A\n",
            "interface A {}\nexport { A }\n",
            "A",
        ),
        (
            "const a = 1, b = 2;\nexport { b, a as ‸default };\n",
            "const a = 1, b = 2;\nexport { b, a };\n",
            "a",
        ),
        (
            "export default function ‸f(a: 1): 1;\nexport default function f(a) {}\n",
            "export function f(a: 1): 1;\nexport function f(a) {}\n",
            "f",
        ),
    ] {
        let expected = (after.to_owned(), name.to_owned());
        assert_eq!(exported_from("src/user-card.tsx", before), Ok(expected));
    }
}

#[test]
fn n48_nv153_a_named_export_becomes_the_default_one() {
    for (before, after) in [
        (
            "export async function ‸f() {}\n",
            "export default async function f() {}\n",
        ),
        ("export ‸class A {}\n", "export default class A {}\n"),
        (
            "export interface ‸A {}\n",
            "export default interface A {}\n",
        ),
        (
            "export const ‸a = 1; // One.\nb();\n",
            "const a = 1; // One.\n\nexport default a;\nb();\n",
        ),
        (
            "export type ‸A = 1;\n",
            "type A = 1;\n\nexport default A;\n",
        ),
        (
            "const a = 1;\nexport { ‸a };\n",
            "const a = 1;\nexport { a as default };\n",
        ),
        (
            "const a = 1;\nexport { a as ‸b };\n",
            "const a = 1;\nexport { a as default };\n",
        ),
    ] {
        let made = exported_from("a.ts", before).map(|(text, _)| text);
        assert_eq!(made.as_deref(), Ok(after), "{before}");
    }
}

#[test]
fn n48_nv153_an_export_that_stays() {
    for (before, expected) in [
        ("const ‸a = 1;\n", Refused::NotAnExport),
        // In the body the caret is about something else.
        ("export function f() { ‸g(); }\n", Refused::NotAnExport),
        ("export { ‸a } from './a';\n", Refused::NotAnExport),
        ("export const ‸a = 1, b = 2;\n", Refused::ExportsSeveral),
        ("export const { ‸a } = b;\n", Refused::ExportsSeveral),
        (
            "export const ‸a = 1;\nexport default 2;\n",
            Refused::HasADefaultExport,
        ),
        (
            "export const a = 1;\nexport default ‸a;\n",
            Refused::IsExported("a".into()),
        ),
    ] {
        assert_eq!(exported_from("a.ts", before), Err(expected), "{before}");
    }
}

/// A file that imports `./a` after the export `N` became what it says, and the places that are not sure.
fn followed(text: &str, becomes: Becomes) -> (String, Vec<&str>) {
    let code = Code::read("typescriptreact", text.into()).unwrap();
    let export = Export {
        becomes,
        name: "N".to_owned(),
        edits: Vec::new(),
    };
    let named = text.match_indices("./a").map(|(at, it)| at..at + it.len());
    let named: Vec<Range<usize>> = named.collect();
    let followed = importers::followed(&code, &named, &export);
    let unsure = followed.unsure.into_iter().map(|range| &text[range]);
    (applied(text, followed.edits), unsure.collect())
}

#[test]
fn n48_nv153_the_imports_of_a_default_export_say_its_name() {
    for (before, after) in [
        ("import N from './a';\n", "import { N } from './a';\n"),
        ("import n from './a';\n", "import { N as n } from './a';\n"),
        (
            "import type N from './a';\n",
            "import type { N } from './a';\n",
        ),
        (
            "import N, { b } from './a';\n",
            "import { N, b } from './a';\n",
        ),
        (
            "import N, {\n  b,\n} from './a';\n",
            "import {\n  N,\n  b,\n} from './a';\n",
        ),
        (
            "import { default as n, b } from './a';\n",
            "import { N as n, b } from './a';\n",
        ),
        (
            "import n, * as all from './a';\nall.default(all.b, n);\n",
            "import { N as n } from './a';\nimport * as all from './a';\nall.N(all.b, n);\n",
        ),
        (
            "export { default } from './a';\nexport { default as M, b } from './a';\nexport { default as N } from './a';\n",
            "export { N as default } from './a';\nexport { N as M, b } from './a';\nexport { N } from './a';\n",
        ),
        (
            "const n = (await import('./a')).default;\nconst { default: m } = await import('./a');\n",
            "const n = (await import('./a')).N;\nconst { N: m } = await import('./a');\n",
        ),
        (
            "lazy(() => import('./a').then((m) => ({ default: m.default })));\n",
            "lazy(() => import('./a').then((m) => ({ default: m.N })));\n",
        ),
        (
            "const a = require('./a');\na.default(a.b);\nlet b: import('./a').default;\n",
            "const a = require('./a');\na.N(a.b);\nlet b: import('./a').N;\n",
        ),
        // Nothing of it is taken.
        (
            "import './a';\nimport { b } from './a';\nexport * from './a';\njest.mock('./a');\n",
            "import './a';\nimport { b } from './a';\nexport * from './a';\njest.mock('./a');\n",
        ),
    ] {
        let expected = (after.to_owned(), Vec::new());
        assert_eq!(followed(before, Becomes::Named), expected, "{before}");
    }
}

#[test]
fn n48_nv153_the_imports_of_a_name_say_the_default_export() {
    for (before, after) in [
        ("import { N } from './a';\n", "import N from './a';\n"),
        ("import { N as n } from './a';\n", "import n from './a';\n"),
        (
            "import { b, N, c } from './a';\n",
            "import N, { b, c } from './a';\n",
        ),
        (
            "import { N, c } from './a';\n",
            "import N, { c } from './a';\n",
        ),
        (
            "import type { N } from './a';\n",
            "import type N from './a';\n",
        ),
        (
            "import type { N, b } from './a';\n",
            "import type { default as N, b } from './a';\n",
        ),
        (
            "import { type N, b } from './a';\n",
            "import { type default as N, b } from './a';\n",
        ),
        (
            "import * as all from './a';\nconst b: all.N = <all.N />;\n",
            "import * as all from './a';\nconst b: all.default = <all.default />;\n",
        ),
        (
            "export { N, b } from './a';\nexport { N as M } from './a';\nexport { N as default } from './a';\n",
            "export { default as N, b } from './a';\nexport { default as M } from './a';\nexport { default } from './a';\n",
        ),
        (
            "export * from './a';\n",
            "export * from './a';\nexport { default as N } from './a';\n",
        ),
        (
            "const { N, b } = await import('./a');\n",
            "const { default: N, b } = await import('./a');\n",
        ),
    ] {
        let expected = (after.to_owned(), Vec::new());
        assert_eq!(followed(before, Becomes::Default), expected, "{before}");
    }
}

#[test]
fn n48_nv153_a_module_that_is_taken_as_a_whole_is_not_sure() {
    for (text, expected) in [
        ("import * as all from './a';\nf(all);\n", "all"),
        ("lazy(() => import('./a'));\n", "import('./a')"),
        ("const { b, ...c } = await import('./a');\n", "{ b, ...c }"),
        (
            "export * as all from './a';\n",
            "export * as all from './a';",
        ),
        (
            "jest.mock('./a', () => ({ default: 1 }));\n",
            "jest.mock('./a', () => ({ default: 1 }))",
        ),
    ] {
        let expected = (text.to_owned(), vec![expected]);
        assert_eq!(followed(text, Becomes::Named), expected, "{text}");
    }
}

fn text_of(rt: &rune::Runtime<State>, path: &str) -> String {
    let tabs = rt.state.editor.tabs();
    let mut tabs = tabs.filter(|tab| tab.name == path);
    tabs.next()
        .map(|tab| tab.edit.text.clone())
        .unwrap_or_default()
}

fn put_the_caret(rt: &mut rune::Runtime<State>, at: usize) {
    rt.update(|s, _| {
        let id = s.editor.front.unwrap();
        s.editor.tab_mut(id).unwrap().edit.set_caret(at);
        s.editor.touched();
    });
    settle(rt, 2);
}

/// Refactor This has the conversion; the files that import it, open or not, follow, and one Undo takes all of it back.
#[test]
fn n48_nv153_the_project_follows_the_export() {
    let own = "export default function sum() {}\n";
    let importer = "import sum from './sum';\nsum();\n";
    let project = TestProject::new()
        .file("sum.ts", own)
        .file("b.ts", importer)
        .file("lib/c.ts", "import total from '../sum';\n");
    let mut rt = window(&project);
    open(&mut rt, "b.ts");
    open(&mut rt, "sum.ts");
    put_the_caret(&mut rt, own.find("sum").unwrap());
    press_keys(&mut rt, "ctrl-t");
    wait_until(&mut rt, "the list", |s| {
        s.editor.parts.refactor.choice.is_some()
    });
    settle(&mut rt, 1);
    click_text(&mut rt, "Convert Between Default and Named Export");
    wait_until(&mut rt, "the export", |s| {
        let mut tabs = s.editor.tabs();
        tabs.any(|tab| tab.edit.text == "export function sum() {}\n")
    });
    wait_until(&mut rt, "the open file", |s| {
        let mut tabs = s.editor.tabs();
        tabs.any(|tab| tab.edit.text == "import { sum } from './sum';\nsum();\n")
    });
    let closed = "import { sum as total } from '../sum';\n";
    wait_until(&mut rt, "the closed file", |_| {
        project.read("lib/c.ts") == closed
    });

    settle(&mut rt, 2);
    rt.update(|s, tx| {
        if let Some(focus) = crate::editor::take_focus(&mut s.editor).then_some(()) {
            let _ = (focus, tx);
        }
    });
    settle(&mut rt, 2);
    press_keys(&mut rt, "cmd-z");
    wait_until(&mut rt, "the undo", |_| {
        project.read("lib/c.ts") == "import total from '../sum';\n"
    });
    assert_eq!(text_of(&rt, "sum.ts"), own);
    assert_eq!(text_of(&rt, "b.ts"), importer);
}

/// A place that takes the module as a whole is shown before anything changes.
#[test]
fn n48_nv153_what_is_not_sure_is_asked() {
    let own = "export const a = 1;\n";
    let project = TestProject::new()
        .file("a.ts", own)
        .file("b.ts", "import * as all from './a';\nf(all);\n");
    let mut rt = window(&project);
    open(&mut rt, "a.ts");
    put_the_caret(&mut rt, own.find("a =").unwrap());
    rt.update(|s, _| {
        convert(s).unwrap();
    });
    let is_open = |s: &State| {
        let form = s.editor.parts.refactor.form.as_ref();
        form.is_some_and(|form| form.title == "Conflicts Detected")
    };
    wait_until(&mut rt, "the question", is_open);
    let form = rt.state.editor.parts.refactor.form.as_ref().unwrap();
    assert!(
        form.lines[0].contains("b.ts:2") && form.lines[0].contains("as a whole"),
        "{:?}",
        form.lines
    );
    assert_eq!(text_of(&rt, "a.ts"), own, "nothing changed yet");
}
