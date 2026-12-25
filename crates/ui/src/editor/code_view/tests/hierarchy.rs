//! The tool window Hierarchy (N28), against a provider that the test plays.

use std::{fs, sync::Arc};

use rune::Runtime;
use webcyclone_core::api::{
    code_insight::{
        CallDirection, Hierarchy, HierarchyCall, HierarchyItem, TypeDirection, TypeMethod,
    },
    commands::Argument,
    languages::{DocumentSymbol, Location, SymbolKind},
    text::{Position, Range},
};

use super::ran;
use crate::{
    editor::{
        code_view::menu::{item_key, opened},
        language::{
            hierarchy::{
                BASE_ON_THIS, CALLS, EXPAND_ALL, IMPORTS, REFRESH, SHOW_IN_EDITOR, TYPES,
                VIEW_OPTIONS, WINDOW,
            },
            sample::{Answers, SampleLanguage},
        },
        tests::{open, window},
    },
    testing::{TestProject, click, element_text, press_keys, select, settle, wait_until},
    tool_windows::{content_key, row_key},
    window::State,
};

const FILE: &str = "src/a.ts";
const OTHER: &str = "src/b.ts";
const TEXT: &str = "\
function size() {
  return area();
}
class Shop extends Place {}
";
const CALLER: &str = "\
import { size } from './a';
function draw() {
  size();
  size();
}
";

fn item(name: &str, kind: SymbolKind, path: &str, line: u32, character: u32) -> HierarchyItem {
    let start = Position::new(line, character);
    let end = Position::new(line, character + name.len() as u32);
    HierarchyItem {
        name: name.into(),
        kind,
        detail: None,
        location: Location {
            path: path.into(),
            range: Range::new(start, end),
        },
        data: name.into(),
    }
}

fn call(item: HierarchyItem, lines: &[u32]) -> HierarchyCall {
    let places = lines
        .iter()
        .map(|line| Range::new(Position::new(*line, 2), Position::new(*line, 6)));
    HierarchyCall {
        item,
        places: places.collect(),
    }
}

/// `draw` calls `size` twice and `main` calls `draw`; `size` calls `area`. `Shop` extends `Place`, `Kiosk` extends `Shop`.
fn answers() -> Answers {
    use CallDirection::{Incoming, Outgoing};
    let function = |name, path, line| item(name, SymbolKind::Function, path, line, 9);
    let class = |name, path, line| item(name, SymbolKind::Class, path, line, 6);
    let size = function("size", FILE, 0);
    let draw = function("draw", OTHER, 1);
    let main = function("main", "node_modules/x/main.js", 0);
    let shop = class("Shop", FILE, 3);
    Answers {
        roots: vec![
            (Hierarchy::Calls, size.clone()),
            (Hierarchy::Types, shop.clone()),
        ],
        calls: [
            (("size".into(), Incoming), vec![call(draw, &[2, 3])]),
            (("draw".into(), Incoming), vec![call(main, &[0])]),
            (
                ("size".into(), Outgoing),
                vec![call(function("area", OTHER, 0), &[1])],
            ),
        ]
        .into(),
        types: [
            (
                ("Shop".into(), TypeDirection::Supertypes),
                vec![class("Place", OTHER, 0)],
            ),
            (
                ("Shop".into(), TypeDirection::Subtypes),
                vec![class("Kiosk", OTHER, 1)],
            ),
        ]
        .into(),
        ..Answers::default()
    }
}

fn started(config: &str) -> (TestProject, Runtime<State>, Arc<SampleLanguage>) {
    let project = TestProject::new()
        .file(FILE, TEXT)
        .file(OTHER, CALLER)
        .file("notes.txt", "size\n")
        .settings(config);
    let mut rt = window(&project);
    let language = SampleLanguage::new(answers());
    let registry = rt.state.project.as_ref().unwrap().registry.clone();
    language.register(&registry).expect("the provider");
    open(&mut rt, FILE);
    settle(&mut rt, 2);
    (project, rt, language)
}

fn wait_for_rows(rt: &mut Runtime<State>, rows: &[&str]) {
    let what = format!("the rows {rows:?}");
    wait_until(rt, &what, |s| s.tool_windows.rows(WINDOW) == rows);
    settle(rt, 2);
}

fn tabs(rt: &Runtime<State>) -> Vec<String> {
    let project = rt.state.project.as_ref().unwrap();
    let tabs = project.tabs_of_tree(WINDOW).unwrap().tabs().tabs;
    tabs.into_iter().map(|tab| tab.label).collect()
}

/// Selects a row of the window with a press: its tree and its number there, in the order they came.
fn select_row(rt: &mut Runtime<State>, row: &str) {
    click(rt, &row_key(WINDOW, row));
    settle(rt, 2);
}

/// Chooses an item of the menu of the window.
fn choose(rt: &mut Runtime<State>, title: &str) {
    ran(rt, VIEW_OPTIONS, Vec::new());
    settle(rt, 2);
    let menu = opened(&rt.state).expect("the menu");
    let at = menu.items().position(|item| item.title == title);
    let at = at.unwrap_or_else(|| panic!("no {title}: {menu:?}"));
    click(rt, &item_key(at));
    settle(rt, 2);
}

fn is_in_front(s: &State, path: &str, line: u32) -> bool {
    let tab = s.editor.front().filter(|tab| tab.name == path);
    tab.is_some_and(|tab| tab.caret_line == line as usize)
}

/// N28, NV-38: the keys open the window with the callers; it is no window of the project before. A row leads to the first
/// call, the menu shows the tree from the other side.
#[test]
fn n28_nv38_who_calls_a_function_and_whom_it_calls() {
    let (_project, mut rt, _language) = started("");
    let is_there = |rt: &Runtime<State>| {
        let project = rt.state.project.as_ref().unwrap();
        let found = project
            .registry
            .find::<webcyclone_core::api::tool_windows::ToolWindow>(WINDOW);
        found.is_some()
    };
    assert!(!is_there(&rt));
    press_keys(&mut rt, "ctrl-alt-h");
    wait_for_rows(&mut rt, &["size", "  draw"]);
    assert!(is_there(&rt));
    assert!(rt.state.shell.places.has_focus(WINDOW));
    assert_eq!(tabs(&rt), ["Callers of size"]);

    select_row(&mut rt, "1:2");
    press_keys(&mut rt, "f4");
    wait_until(&mut rt, "the first call", |s| is_in_front(s, OTHER, 2));

    choose(&mut rt, "Callee Functions");
    wait_for_rows(&mut rt, &["size", "  area"]);
    assert_eq!(tabs(&rt), ["Callees of size"]);
}

/// N28, NV-39: a class stands under the ones above it and over the ones below.
#[test]
fn n28_nv39_what_is_above_a_class_and_below_it() {
    let (_project, mut rt, _language) = started("");
    press_keys(&mut rt, "ctrl-h");
    wait_for_rows(&mut rt, &["Place", "  Shop", "    Kiosk"]);
    // The keys are the ones that delete a letter in the fields of macOS.
    assert_eq!(rt.state.editor.front().unwrap().edit.text, TEXT);
    assert_eq!(tabs(&rt), ["Hierarchy of Shop"]);
    choose(&mut rt, "Supertypes");
    wait_for_rows(&mut rt, &["Shop", "  Place"]);
    choose(&mut rt, "Subtypes");
    wait_for_rows(&mut rt, &["Shop", "  Kiosk"]);
}

/// N28, NV-40: the keys in a method open the classes around its class with what each does with the method, and a row leads to
/// the method; outside of a class there is a note. Refresh keeps the method.
#[test]
fn n28_nv40_what_the_classes_do_with_a_method() {
    let (_project, mut rt, language) = started("");
    press_keys(&mut rt, "cmd-shift-h");
    let note = |s: &State| s.editor.language.tools.note().map(str::to_owned);
    wait_until(&mut rt, "there is no method", |s| {
        note(s).is_some_and(|note| note.starts_with("There is no method of a class"))
    });
    let whole = Range::new(Position::new(0, 0), Position::new(9, 0));
    let symbol = |name: &str, kind, depth| DocumentSymbol {
        name: name.into(),
        detail: None,
        kind,
        depth,
        range: whole,
        selection: Range::at(Position::new(3, 6)),
    };
    let method = |line: Option<u32>, has_body, is_concrete| TypeMethod {
        location: line.map(|line| Location {
            path: OTHER.into(),
            range: Range::at(Position::new(line, 0)),
        }),
        has_body,
        is_concrete,
    };
    language.says(|answers| {
        let symbols = vec![
            symbol("Shop", SymbolKind::Class, 0),
            symbol("close", SymbolKind::Method, 1),
            symbol("open", SymbolKind::Method, 1),
        ];
        answers.symbols.insert(FILE.into(), symbols);
        let does = [
            ("Place", method(Some(2), false, false)),
            ("Shop", method(Some(3), true, true)),
            ("Kiosk", method(None, false, true)),
        ];
        let does = does.map(|(name, method)| ((name.to_owned(), "open".to_owned()), method));
        answers.methods = does.into();
    });
    press_keys(&mut rt, "cmd-shift-h");
    wait_for_rows(&mut rt, &["Place", "  Shop", "    Kiosk"]);
    assert_eq!(tabs(&rt), ["Method Hierarchy of Shop.open"]);
    let shown = element_text(&rt, &content_key(WINDOW)).unwrap();
    for word in ["declares it", "inherits it"] {
        assert!(shown.contains(word), "{word}: {shown}");
    }
    ran(&mut rt, REFRESH, Vec::new());
    settle(&mut rt, 20);
    wait_for_rows(&mut rt, &["Place", "  Shop", "    Kiosk"]);
    assert_eq!(tabs(&rt), ["Method Hierarchy of Shop.open"]);
    select_row(&mut rt, "1:2");
    press_keys(&mut rt, "f4");
    wait_until(&mut rt, "the method", |s| is_in_front(s, OTHER, 3));
}

/// N28, NV-41: Expand All, and the scope that a person chooses; the setting is there in the next run.
#[test]
fn n28_nv41_everything_is_expanded_and_the_scope_hides() {
    let (_project, mut rt, language) = started("");
    ran(&mut rt, CALLS, Vec::new());
    wait_for_rows(&mut rt, &["size", "  draw"]);
    let asked = |language: &SampleLanguage| {
        let asked = language.asked().into_iter();
        asked.filter(|it| it.contains("calls of")).count()
    };
    assert_eq!(asked(&language), 1, "only what is seen");
    ran(&mut rt, EXPAND_ALL, Vec::new());
    wait_for_rows(&mut rt, &["size", "  draw", "    main"]);
    choose(&mut rt, "Project Files");
    wait_for_rows(&mut rt, &["size", "  draw"]);
    choose(&mut rt, "All Places");
    wait_for_rows(&mut rt, &["size", "  draw", "    main"]);
}

/// N28, NV-41: a pinned tab stays when another tree is opened; a row has a tree of its own.
#[test]
fn n28_nv41_a_pinned_tab_stays() {
    let (_project, mut rt, _language) = started("");
    ran(&mut rt, CALLS, Vec::new());
    wait_for_rows(&mut rt, &["size", "  draw"]);
    choose(&mut rt, "Pin Tab");
    select_row(&mut rt, "1:2");
    let row = rt.state.tool_windows.selected_element(WINDOW).unwrap();
    let args = vec![Argument::new("element", row.as_str())];
    ran(&mut rt, BASE_ON_THIS, args);
    wait_for_rows(&mut rt, &["draw", "  main"]);
    assert_eq!(tabs(&rt), ["Callers of size", "Callers of draw"]);
    choose(&mut rt, "Close Tab");
    wait_for_rows(&mut rt, &["size", "  draw"]);
    assert_eq!(tabs(&rt), ["Callers of size"]);
}

/// N28, NV-41: with Navigate with Single Click the editor shows the row that is selected, and the focus stays in the tree.
#[test]
fn n28_nv41_the_editor_shows_what_is_selected() {
    let config = "[editor]\nhierarchy-autoscroll-to-source = true\n";
    let (_project, mut rt, _language) = started(config);
    ran(&mut rt, CALLS, Vec::new());
    wait_for_rows(&mut rt, &["size", "  draw"]);
    select_row(&mut rt, "1:2");
    wait_until(&mut rt, "the call", |s| is_in_front(s, OTHER, 2));
    assert!(rt.state.shell.places.has_focus(WINDOW));
    // A row that a person left before its command came is not shown.
    let first = rt.state.tool_windows.selected_element(WINDOW).unwrap();
    select_row(&mut rt, "1:1");
    wait_until(&mut rt, "the declaration", |s| is_in_front(s, FILE, 0));
    let args = vec![Argument::new("element", first.as_str())];
    ran(&mut rt, SHOW_IN_EDITOR, args);
    settle(&mut rt, 5);
    assert!(is_in_front(&rt.state, FILE, 0));
}

/// N28, NV-41: Refresh asks about the name where it is now.
#[test]
fn n28_nv41_refresh_asks_again() {
    let (_project, mut rt, language) = started("");
    ran(&mut rt, CALLS, Vec::new());
    wait_for_rows(&mut rt, &["size", "  draw"]);
    select(&mut rt, 0..0);
    rt.state.editor.front_mut().unwrap().edit.insert("// one\n");
    rt.state.editor.touched();
    language.says(|answers| {
        let moved = item("size", SymbolKind::Function, FILE, 1, 9);
        answers.roots = vec![(Hierarchy::Calls, moved)];
        let caller = item("other", SymbolKind::Function, OTHER, 1, 9);
        let calls = vec![call(caller, &[2])];
        answers
            .calls
            .insert(("size".into(), CallDirection::Incoming), calls);
    });
    language.forget_the_questions();
    ran(&mut rt, REFRESH, Vec::new());
    wait_for_rows(&mut rt, &["size", "  other"]);
    let asked = language.asked();
    let again = format!("tree of Calls {FILE} 1:9");
    assert!(asked.contains(&again), "{asked:?}");
}

/// N28, NV-41: the file of the tree has the rows as they are shown.
#[test]
fn n28_nv41_the_tree_as_a_file() {
    let (project, mut rt, _language) = started("");
    ran(&mut rt, CALLS, Vec::new());
    wait_for_rows(&mut rt, &["size", "  draw"]);
    choose(&mut rt, "Export to Text File…");
    assert!(rt.file_dialog().is_some());
    let file = project.root().join("tree.txt");
    rt.resolve_file_dialog(Some(file.clone())).unwrap();
    let text = "size  src/a.ts\n    draw  src/b.ts  2 calls\n";
    wait_until(&mut rt, "the file", |_| {
        fs::read_to_string(&file).is_ok_and(|written| written == text)
    });
    choose(&mut rt, "Export to Text File…");
    // A directory with files is there.
    rt.resolve_file_dialog(Some(project.root().join("src")))
        .unwrap();
    wait_until(&mut rt, "why not", |s| {
        s.editor.language.tools.note().is_some()
    });
}

/// N28: where there is nothing to show a note says so, and the window does not open.
#[test]
fn n28_nothing_at_the_caret() {
    let (_project, mut rt, language) = started("");
    language.says(|answers| answers.roots.clear());
    ran(&mut rt, TYPES, Vec::new());
    wait_until(&mut rt, "a note", |s| {
        s.editor.language.tools.note().is_some()
    });
    let note = rt.state.editor.language.tools.note().unwrap();
    assert_eq!(note, "There is no class or interface at the caret");
    assert!(!rt.state.shell.places.is_shown(WINDOW));

    open(&mut rt, "notes.txt");
    settle(&mut rt, 2);
    ran(&mut rt, CALLS, Vec::new());
    let expected = "Call Hierarchy: no language server knows it for this file";
    wait_until(&mut rt, "another note", |s| {
        s.editor.language.tools.note() == Some(expected)
    });
}

/// N54, NV-191, RN-126: Import Hierarchy of the file in front, or of a row of the window Project: what it imports and,
/// from the other side, who imports it. A file from elsewhere has none.
#[test]
fn n54_nv191_the_imports_of_a_file() {
    const MAIN: &str = "\
import { useState } from 'react';
import { size } from './a';
import type { Shop } from './a';
import './none';
";
    let project = TestProject::new()
        .file(FILE, "import { main } from './main';\n")
        .file(OTHER, CALLER)
        .file("src/main.ts", MAIN)
        .file("src/page.ts", "")
        .file(
            "page.html",
            "<a href=\"https://example.com/\"></a>\n<script src=\"./src/page.ts\"></script>\n",
        );
    let mut rt = window(&project);
    // A page of the web is no file that a page imports.
    open(&mut rt, "page.html");
    ran(&mut rt, IMPORTS, Vec::new());
    wait_for_rows(&mut rt, &["page.html", "  page.ts"]);
    open(&mut rt, "src/main.ts");
    ran(&mut rt, IMPORTS, Vec::new());
    wait_for_rows(&mut rt, &["main.ts", "  react", "  a.ts", "  ./none"]);
    assert_eq!(tabs(&rt), ["Imports of main.ts"]);
    assert!(rt.state.shell.places.has_focus(WINDOW));
    // The circle ends where it closes.
    ran(&mut rt, EXPAND_ALL, Vec::new());
    let rows = ["main.ts", "  react", "  a.ts", "    main.ts", "  ./none"];
    wait_for_rows(&mut rt, &rows);

    ran(&mut rt, IMPORTS, vec![Argument::new("element", FILE)]);
    wait_for_rows(&mut rt, &["a.ts", "  main.ts"]);
    choose(&mut rt, "Files That Import It");
    wait_for_rows(&mut rt, &["a.ts", "  b.ts", "  main.ts"]);
    assert_eq!(tabs(&rt), ["Importers of a.ts"]);
    // Refresh reads the files again.
    fs::write(project.root().join(OTHER), "function draw() {}\n").unwrap();
    ran(&mut rt, REFRESH, Vec::new());
    wait_for_rows(&mut rt, &["a.ts", "  main.ts"]);

    let args = vec![Argument::new("element", "/etc/hosts")];
    ran(&mut rt, IMPORTS, args);
    let note = rt.state.editor.language.tools.note();
    assert_eq!(note, Some("/etc/hosts is not in the project"));
    assert_eq!(tabs(&rt), ["Importers of a.ts"]);
}
