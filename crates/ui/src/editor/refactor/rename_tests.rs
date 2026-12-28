//! Refactor This and what Rename asks (N46, docs/decisions/0187), in the window: on `rune::Runtime` with the core on a
//! temporary project and a provider that says what the test tells it.

use std::{fs, sync::Arc};

use rune::{Key, Runtime};
use webcyclone_core::api::{
    documents::DocumentEdits,
    languages::{CodeAction, CodeActionKind, RenameCheck, RenameTarget},
    text::{Range, TextEdit},
};

use super::{
    asked::DO_REFACTOR,
    form_view::{
        CANCEL_ID, CONFIRM_ID, ERROR_ID, FORM, LINES_ID, PREVIEW_ID, field_key, offer_key,
    },
    preview,
    rename::{DYNAMIC_ID, FILE_ID, MENTIONS_ID, MORE_ID, TEXTS_ID},
};
use crate::{
    editor::{
        language::{
            sample::{Answers, SampleLanguage},
            tests::{answered, press, put_caret, text, typed, window_of},
            windows::FIND_WINDOW,
        },
        text::position,
    },
    testing::{TestProject, click, element_text, press_keys, settle, wait_until},
    tool_windows::action_key,
    window::State,
};

/// The file of the window ([`window_of`]).
const FILE: &str = "src/a.ts";
const OTHER: &str = "src/other.ts";

type Window = (TestProject, Runtime<State>, Arc<SampleLanguage>);

/// A window with `text` in front and the caret in the first `old`, which the provider renames in the files of `places`:
/// the path, its text and which of the `old` in it.
fn renames(
    project: TestProject,
    text: &str,
    old: &str,
    places: &[(&str, &str, &[usize])],
) -> Window {
    let (project, mut rt, language) = window_of(project, text, Answers::default());
    let at = text.find(old).expect("the name");
    put_caret(&mut rt, at + 1);
    let range =
        |text: &str, at: usize| Range::new(position(text, at), position(text, at + old.len()));
    let target = RenameTarget {
        range: range(text, at),
        placeholder: old.into(),
    };
    let mut edits = Vec::new();
    for (path, text, numbers) in places {
        let found: Vec<usize> = text.match_indices(old).map(|(at, _)| at).collect();
        let ranges = numbers.iter().map(|number| range(text, found[*number]));
        let tab = rt.state.editor.named(path);
        edits.push(DocumentEdits {
            path: (*path).into(),
            version: tab.map(|tab| tab.version),
            edits: ranges.map(|range| TextEdit::new(range, "")).collect(),
        });
    }
    language.says(|answers| {
        answers.rename_check = Some(RenameCheck::Possible(target));
        answers.renamed = edits;
    });
    (project, rt, language)
}

/// The provider gives the edits for this name.
fn to(language: &SampleLanguage, new: &str) {
    language.says(|answers| {
        let edits = answers.renamed.iter_mut().flat_map(|of| &mut of.edits);
        edits.for_each(|edit| edit.new_text = new.into());
    });
}

/// The field in the text is open.
fn start(rt: &mut Runtime<State>) {
    press_keys(rt, "shift-f6");
    answered(rt);
    assert!(rt.state.editor.language.tools.renaming().is_some());
}

fn is_asked(rt: &mut Runtime<State>) {
    wait_until(rt, "the dialog", |s| s.editor.parts.refactor.form.is_some());
    settle(rt, 2);
    assert!(rt.find(FORM).is_some(), "it is in the window");
}

fn disk(project: &TestProject, path: &str) -> String {
    fs::read_to_string(project.root().join(path)).unwrap_or_else(|_| format!("no {path}"))
}

/// The rows of the window Find, once all of them are there.
fn found(rt: &mut Runtime<State>) -> Vec<String> {
    wait_until(rt, "the preview", |s| {
        let rows = s.tool_windows.rows(FIND_WINDOW);
        preview::is_shown(s) && rows.len() > 1 && !rows.iter().any(|row| row.trim() == "…")
    });
    let rows = rt.state.tool_windows.rows(FIND_WINDOW).into_iter();
    rows.map(|row| row.trim().to_owned()).collect()
}

fn until_text(rt: &mut Runtime<State>, expected: &str) {
    wait_until(rt, "the text", |s| {
        s.editor
            .front()
            .is_some_and(|tab| tab.edit.text == expected)
    });
    settle(rt, 2);
}

fn labels(rt: &Runtime<State>) -> Vec<String> {
    let choice = rt.state.editor.parts.refactor.choice.as_ref();
    let rows = choice.into_iter().flat_map(|choice| choice.rows());
    rows.map(|row| row.label.clone()).collect()
}

/// NV-137: the key lists what works at the caret, a digit chooses it.
#[test]
fn n46_nv137_a_digit_chooses_in_the_list_of_the_refactorings() {
    let code = "const one = two(3);\n\n";
    let (_project, mut rt, _language) = window_of(TestProject::new(), code, Answers::default());
    let is_open = |s: &State| s.editor.parts.refactor.choice.is_some();
    put_caret(&mut rt, code.len());
    press_keys(&mut rt, "ctrl-t");
    wait_until(&mut rt, "the list", is_open);
    let everywhere = ["Move…", "Copy File To…"];
    assert_eq!(labels(&rt), everywhere, "nothing else works here");
    press(&mut rt, Key::Escape);
    assert!(!is_open(&rt.state));

    put_caret(&mut rt, code.find("3").unwrap());
    press_keys(&mut rt, "ctrl-t");
    wait_until(&mut rt, "the list", is_open);
    settle(&mut rt, 1);
    let expected = [
        "Rename…",
        "Move…",
        "Copy File To…",
        "Introduce Variable…",
        "Introduce Constant…",
        "Extract Method…",
    ];
    assert_eq!(labels(&rt), expected);
    let choice = rt.state.editor.parts.refactor.choice.as_ref().unwrap();
    let keys = choice.rows()[3].detail.as_deref().unwrap_or_default();
    assert!(keys.ends_with('V'), "its keys are shown: {keys}");
    typed(&mut rt, "9");
    assert_eq!(labels(&rt).len(), 6, "no line has this digit");
    typed(&mut rt, "4");
    wait_until(&mut rt, "the expressions", |s| {
        let choice = s.editor.parts.refactor.choice.as_ref();
        choice.is_some_and(|choice| choice.rows()[0].label == "3")
    });
    typed(&mut rt, "1");
    assert_eq!(labels(&rt).len(), 2, "the expressions have no digits");
    assert_eq!(text(&rt), code);
}

/// N16: what the server can do besides comes after ours, shows what it changes and is done with one more Enter, as one step
/// of undo. The one that ours stands for is left out.
#[test]
fn n16_the_refactorings_of_the_server_come_after_ours() {
    let code = "function area(a: number, b: number) { return a * b; }\n";
    let action = |title: &str, data: &str| CodeAction {
        title: title.into(),
        kind: CodeActionKind::Refactoring,
        preferred: false,
        data: data.into(),
    };
    let (parameters, returned) = (
        "Convert parameters to destructured object",
        "Infer function return type",
    );
    let at = position(code, code.find(") {").unwrap() + 1);
    let edits = vec![DocumentEdits {
        path: FILE.into(),
        version: Some(1),
        edits: vec![TextEdit::new(Range::at(at), ": number")],
    }];
    let answers = Answers {
        actions: vec![
            action(parameters, "parameters"),
            action(returned, "returned"),
        ],
        previews: [("returned".to_owned(), edits.clone())].into(),
        edits_of: [("returned".to_owned(), edits)].into(),
        ..Answers::default()
    };
    let (_project, mut rt, _language) = window_of(TestProject::new(), code, answers);
    let name = code.find("area").unwrap() + 1;
    put_caret(&mut rt, name);
    press_keys(&mut rt, "ctrl-t");
    answered(&mut rt);
    let lines = labels(&rt);
    assert_eq!(lines[0], "Rename…");
    assert!(
        lines
            .iter()
            .any(|line| line == "Convert Parameters to Destructured Object"),
        "{lines:?}"
    );
    assert_eq!(lines.last().map(String::as_str), Some(returned));
    assert!(!lines.iter().any(|line| line == parameters), "{lines:?}");

    press(&mut rt, Key::End);
    press(&mut rt, Key::Enter);
    wait_until(&mut rt, "what it changes", |s| {
        let pick = s.editor.language.tools.pick();
        let preview = pick.and_then(|pick| pick.preview.as_ref());
        preview.is_some_and(|preview| !preview.lines.is_empty())
    });
    assert_eq!(text(&rt), code, "nothing is done yet");
    press(&mut rt, Key::Enter);
    answered(&mut rt);
    let changed = code.replace(") {", "): number {");
    wait_until(&mut rt, "the edit", |s| {
        s.editor.front().is_some_and(|tab| tab.edit.text == changed)
    });
    press_keys(&mut rt, "cmd-z");
    settle(&mut rt, 2);
    assert_eq!(text(&rt), code);
}

/// Where nothing of ours works the list waits for the server, and nothing is said before it answers; one that was closed does
/// not come back.
#[test]
fn n16_a_list_that_was_closed_does_not_come_back() {
    let answers = Answers {
        actions: vec![CodeAction {
            title: "Infer function return type".into(),
            kind: CodeActionKind::Refactoring,
            preferred: false,
            data: "returned".into(),
        }],
        ..Answers::default()
    };
    let (_project, mut rt, language) = window_of(TestProject::new(), "let a;\n", answers);
    language.hold();
    press_keys(&mut rt, "ctrl-t");
    let is_open = |s: &State| s.editor.parts.refactor.choice.is_some();
    wait_until(&mut rt, "the list", is_open);
    press(&mut rt, Key::Escape);
    language.release();
    answered(&mut rt);
    assert!(!is_open(&rt.state));
}

/// NV-139: the key pressed again opens the dialog: names that are suggested, what else is looked for. What is no code is
/// shown first, one undo takes all of it back.
#[test]
fn n46_nv139_the_second_key_asks_what_else_is_renamed() {
    let code = "let it: UserName = get();\n// it is said\nit.it;\n";
    let other = "x.it;\n";
    let project = TestProject::new()
        .settings("[editor]\nautosave = false\n")
        .file(OTHER, other)
        .file("notes.md", "it is here\n");
    let places: [(&str, &str, &[usize]); 1] = [(FILE, code, &[0, 2])];
    let (project, mut rt, language) = renames(project, code, "it", &places);
    start(&mut rt);
    press_keys(&mut rt, "shift-f6");
    is_asked(&mut rt);
    assert!(rt.state.editor.language.tools.renaming().is_none());
    let offers = |rt: &Runtime<State>| {
        let form = rt.state.editor.parts.refactor.form.as_ref();
        form.expect("the dialog").fields[0].offers.clone()
    };
    assert_eq!(offers(&rt), ["userName", "name", "get"]);
    assert!(rt.find(FILE_ID).is_none(), "no file has this name");
    click(&mut rt, &offer_key(0, 1));
    let typed_name = |rt: &Runtime<State>| {
        let form = rt.state.editor.parts.refactor.form.as_ref();
        form.map(|form| form.fields[0].edit.text.clone())
    };
    assert_eq!(typed_name(&rt).as_deref(), Some("name"));
    click(&mut rt, MENTIONS_ID);
    click(&mut rt, TEXTS_ID);
    click(&mut rt, DYNAMIC_ID);
    to(&language, "name");
    click(&mut rt, CONFIRM_ID);
    assert_eq!(
        found(&mut rt),
        [
            "Refactoring Preview: it becomes name. Places to change: 6, files: 3",
            "References in code",
            FILE,
            "let it: UserName = get();",
            "it.it;",
            "Dynamic references",
            FILE,
            "it.it;",
            OTHER,
            "x.it;",
            "In comments and strings",
            FILE,
            "// it is said",
            "Text occurrences",
            "notes.md",
            "it is here",
        ]
    );
    assert_eq!(text(&rt), code, "nothing is changed yet");
    click(&mut rt, &action_key(FIND_WINDOW, DO_REFACTOR));
    let after = "let name: UserName = get();\n// name is said\nname.name;\n";
    until_text(&mut rt, after);
    assert_eq!(disk(&project, OTHER), "x.name;\n");
    assert_eq!(disk(&project, "notes.md"), "name is here\n");

    rt.update(|s, _| {
        crate::editor::take_focus(&mut s.editor);
    });
    settle(&mut rt, 2);
    press_keys(&mut rt, "cmd-z");
    until_text(&mut rt, code);
    wait_until(&mut rt, "the file of the disk", |_| {
        disk(&project, OTHER) == other
    });
}

/// NV-139: the button of the field opens the dialog too, with what was typed; a name that is none is refused there; what is
/// code only is renamed at once.
#[test]
fn n46_nv139_the_dialog_refuses_what_is_no_name() {
    let code = "let it = 1;\nit;\n";
    let places: [(&str, &str, &[usize]); 1] = [(FILE, code, &[0, 1])];
    let (_project, mut rt, language) = renames(TestProject::new(), code, "it", &places);
    start(&mut rt);
    typed(&mut rt, "one");
    click(&mut rt, MORE_ID);
    is_asked(&mut rt);
    for (name, error) in [
        ("1a", "The code cannot have this name"),
        ("class", "The code cannot have this name"),
        ("", "Type a name"),
    ] {
        rt.update(|s, _| {
            let form = s.editor.parts.refactor.form.as_mut().unwrap();
            form.fields[0].edit = rune::TextEdit::new(name);
        });
        settle(&mut rt, 1);
        click(&mut rt, CONFIRM_ID);
        let said = element_text(&rt, ERROR_ID).unwrap_or_default();
        assert!(said.contains(error), "{name}: {said}");
    }
    assert!(rt.find(&field_key(0)).is_some());
    typed(&mut rt, "two");
    to(&language, "two");
    press(&mut rt, Key::Enter);
    until_text(&mut rt, "let two = 1;\ntwo;\n");
    assert!(!preview::is_shown(&rt.state));
}

/// NV-141: a name that is there already is asked about: Cancel changes nothing, Show in View has the conflicts in the
/// tree, Continue renames.
#[test]
fn n46_nv141_a_name_that_is_taken_is_asked_about() {
    let code = "const one = 1;\nconst two = one;\n";
    let after = "const two = 1;\nconst two = two;\n";
    let places: [(&str, &str, &[usize]); 1] = [(FILE, code, &[0, 1])];
    let (_project, mut rt, language) = renames(TestProject::new(), code, "one", &places);
    to(&language, "two");
    let ask = |rt: &mut Runtime<State>| {
        start(rt);
        typed(rt, "two");
        press(rt, Key::Enter);
        is_asked(rt);
        assert_eq!(text(rt), code, "nothing is changed yet");
    };
    ask(&mut rt);
    let lines = element_text(&rt, LINES_ID).unwrap_or_default();
    let line = "src/a.ts:2: two is declared here already";
    assert!(lines.contains(line), "{lines}");
    click(&mut rt, CANCEL_ID);
    settle(&mut rt, 2);
    assert!(rt.state.editor.parts.refactor.form.is_none());
    assert_eq!(text(&rt), code);

    ask(&mut rt);
    click(&mut rt, PREVIEW_ID);
    let rows = found(&mut rt);
    assert_eq!(rows[1], "Conflicts Detected");
    assert!(rows[2].contains("two is declared here already"), "{rows:?}");
    assert_eq!(text(&rt), code);

    rt.update(|s, _| {
        crate::editor::take_focus(&mut s.editor);
    });
    settle(&mut rt, 2);
    ask(&mut rt);
    click(&mut rt, CONFIRM_ID);
    until_text(&mut rt, after);
}

/// NV-140: the file with the name of its class follows it: by itself from the dialog, after a question from the field in
/// the text.
#[test]
fn n46_nv140_the_file_follows_the_name_of_its_class() {
    let code = "import { CartService } from './cart.service';\nnew CartService();\n";
    let service = "export class CartService {}\n";
    let path = "src/cart.service.ts";
    let project = || TestProject::new().file(path, service);
    let places: [(&str, &str, &[usize]); 2] = [(FILE, code, &[0, 1]), (path, service, &[0])];
    let after = "import { WishStore } from './wish.store';\nnew WishStore();\n";
    let is_done = |rt: &mut Runtime<State>, project: &TestProject| {
        until_text(rt, after);
        assert_eq!(
            disk(project, "src/wish.store.ts"),
            "export class WishStore {}\n"
        );
        assert_eq!(disk(project, path), format!("no {path}"));
    };

    let (disk_of, mut rt, language) = renames(project(), code, "CartService", &places);
    to(&language, "WishStore");
    start(&mut rt);
    typed(&mut rt, "WishStore");
    press(&mut rt, Key::Enter);
    is_asked(&mut rt);
    assert_eq!(text(&rt), after.replace("wish.store", "cart.service"));
    let asked = element_text(&rt, FORM).unwrap_or_default();
    assert!(asked.contains("wish.store.ts"), "{asked}");
    click(&mut rt, CONFIRM_ID);
    is_done(&mut rt, &disk_of);

    let (disk_of, mut rt, language) = renames(project(), code, "CartService", &places);
    to(&language, "WishStore");
    start(&mut rt);
    typed(&mut rt, "WishStore");
    press_keys(&mut rt, "shift-f6");
    is_asked(&mut rt);
    assert!(rt.find(FILE_ID).is_some());
    click(&mut rt, CONFIRM_ID);
    is_done(&mut rt, &disk_of);
}
