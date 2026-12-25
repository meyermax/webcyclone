//! Safe Delete, Find Usages of a file and Copy (N50, docs/decisions/0187), in the window: on `rune::Runtime` with the
//! core on a temporary project. The Trash is a directory of the test.

use std::fs;

use rune::{Key, Runtime};
use webcyclone_core::{
    api::{
        commands::Argument,
        errors::ApiError,
        languages::{Location, Target},
        text::Range,
        values::Value,
    },
    writes,
};

use super::{
    asked::REFERENCES,
    copying::{COPY_TO, OPENS_ID},
    delete::{FIND_FILE_USAGES, MENTIONS_ID, SAFE_DELETE_FILE},
    form_view::{CONFIRM_ID, ERROR_ID, FORM, LINES_ID, PREVIEW_ID, field_key},
};
use crate::{
    editor::{
        files::{COPY_FILE, OTHERS, TO},
        language::{
            sample::Answers,
            tests::{press, put_caret, text, typed, window_of},
            windows::FIND_WINDOW,
        },
        plugin::PATH,
        tests::{answer_of, open, window},
        text::position,
    },
    testing::{TestProject, click, element_text, press_keys, settle, wait_until},
    window::State,
};

/// The file of [`window_of`].
const FILE: &str = "src/a.ts";
const USER: &str = "export const user = 1;\n";
const MAIN: &str = "import { user } from './user';\n\n// user.ts has the user.\nuser;\n";

fn project() -> TestProject {
    TestProject::new()
        .settings("[editor]\nautosave = false\n")
        .file("src/user.ts", USER)
        .file("src/main.ts", MAIN)
        .file("src/alone.ts", "import './user';\n")
}

fn ran(rt: &mut Runtime<State>, command: &str, args: Vec<Argument>) -> Result<(), String> {
    let calls = rt.state.project.as_ref().expect("a project").calls.clone();
    let call = calls.run_command_by_person(command, args);
    let answer = answer_of(rt, call.expect("the command is registered"));
    settle(rt, 2);
    answer.map_err(|error: ApiError| error.code)
}

fn of(path: &str) -> Vec<Argument> {
    vec![Argument::new(PATH, path)]
}

fn disk(project: &TestProject, path: &str) -> String {
    fs::read_to_string(project.root().join(path)).unwrap_or_else(|_| format!("no {path}"))
}

fn title(s: &State) -> Option<&str> {
    let form = s.editor.parts.refactor.form.as_ref();
    form.map(|form| form.title.as_str())
}

fn until_asked(rt: &mut Runtime<State>, expected: &str) {
    wait_until(rt, expected, |s| title(s) == Some(expected));
    settle(rt, 2);
    assert!(rt.find(FORM).is_some(), "it is in the window");
}

fn until_no_dialog(rt: &mut Runtime<State>) {
    wait_until(rt, "the dialog is gone", |s| title(s).is_none());
}

/// The rows of the window Find, once all of them are there.
fn found(rt: &mut Runtime<State>, first: &str) -> Vec<String> {
    wait_until(rt, first, |s| {
        let rows = s.tool_windows.rows(FIND_WINDOW);
        rows.first().is_some_and(|row| row.contains(first))
            && !rows.iter().any(|row| row.trim() == "…")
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

/// NV-45, UI-69: who imports a file, and who imports something of a directory; what is in the directory itself does not
/// count, nor do comments. An alias names a file of its own directory by the whole way, which a move of the directory changes.
#[test]
fn n50_nv45_the_usages_of_a_file_are_in_the_window_find() {
    let options = r#"{"compilerOptions": {"paths": {"@/*": ["./*"]}}}"#;
    let inside = "import './b';\nimport '../in/b';\nimport '@/lib/in/b';\n";
    let project = project()
        .file("tsconfig.json", options)
        .file("lib/in/a.ts", inside)
        .file("lib/in/b.ts", "1;\n")
        .file("lib/out.ts", "export * from './in/b';\n");
    let mut rt = window(&project);
    assert_eq!(ran(&mut rt, FIND_FILE_USAGES, of("src/user.ts")), Ok(()));
    let rows = found(&mut rt, "user.ts");
    for line in ["import { user } from './user';", "import './user';"] {
        assert!(rows.iter().any(|row| row.contains(line)), "{rows:?}");
    }
    assert!(!rows.iter().any(|row| row.contains("//")), "{rows:?}");

    assert_eq!(ran(&mut rt, FIND_FILE_USAGES, of("lib/in")), Ok(()));
    wait_until(&mut rt, "the other search", |s| {
        let rows = s.tool_windows.rows(FIND_WINDOW);
        rows.iter().any(|row| row.contains("'./in/b'"))
    });
    let rows = rt.state.tool_windows.rows(FIND_WINDOW);
    for inside in ["'./b'", "'../in/b'", "'@/lib/in/b'"] {
        assert!(!rows.iter().any(|row| row.contains(inside)), "{rows:?}");
    }
    let missing = ran(&mut rt, FIND_FILE_USAGES, of("src/none.ts"));
    assert_eq!(missing, Err("project.not-found".into()));
}

/// NV-152, UI-63: a file that others import stays until the person says so; the places are shown.
#[test]
fn n50_nv152_a_file_that_is_used_is_not_deleted_at_once() {
    let trash = tempfile::tempdir().unwrap();
    let trashed = writes::trash_into(trash.path());
    let project = project();
    let mut rt = window(&project);
    open(&mut rt, "src/user.ts");
    assert_eq!(ran(&mut rt, SAFE_DELETE_FILE, of("src/user.ts")), Ok(()));
    until_asked(&mut rt, "Safe Delete");
    let words = element_text(&rt, FORM).unwrap_or_default();
    assert!(words.contains("It goes to the Trash"), "{words}");
    click(&mut rt, CONFIRM_ID);
    until_asked(&mut rt, "Usages Detected");
    let lines = element_text(&rt, LINES_ID).unwrap_or_default();
    assert!(lines.contains("src/main.ts:1") && lines.contains("src/alone.ts:1"));
    assert!(!lines.contains("src/main.ts:3"), "the comment: {lines}");
    assert_eq!(disk(&project, "src/user.ts"), USER);

    click(&mut rt, PREVIEW_ID);
    until_no_dialog(&mut rt);
    found(&mut rt, "user.ts");
    assert_eq!(disk(&project, "src/user.ts"), USER, "the places only");

    assert_eq!(ran(&mut rt, SAFE_DELETE_FILE, of("src/user.ts")), Ok(()));
    until_asked(&mut rt, "Safe Delete");
    click(&mut rt, MENTIONS_ID);
    click(&mut rt, CONFIRM_ID);
    until_asked(&mut rt, "Usages Detected");
    let lines = element_text(&rt, LINES_ID).unwrap_or_default();
    assert!(lines.contains("src/main.ts:3"), "the comment: {lines}");
    click(&mut rt, CONFIRM_ID);
    wait_until(&mut rt, "the file is in the Trash", |s| {
        s.editor.named("src/user.ts").is_none()
    });
    assert_eq!(trashed.trashed().len(), 1);
    assert_eq!(disk(&project, "src/user.ts"), "no src/user.ts");
    assert_eq!(disk(&project, "src/main.ts"), MAIN, "nothing else changes");
}

/// NV-152: a file that nobody names goes with the one answer.
#[test]
fn n50_nv152_a_file_that_nobody_uses_goes() {
    let trash = tempfile::tempdir().unwrap();
    let trashed = writes::trash_into(trash.path());
    let project = project();
    let mut rt = window(&project);
    assert_eq!(ran(&mut rt, SAFE_DELETE_FILE, of("src/alone.ts")), Ok(()));
    until_asked(&mut rt, "Safe Delete");
    click(&mut rt, CONFIRM_ID);
    wait_until(&mut rt, "the file is in the Trash", |_| {
        trashed.trashed().len() == 1
    });
    until_no_dialog(&mut rt);
    assert_eq!(disk(&project, "src/alone.ts"), "no src/alone.ts");
}

/// NV-152: what nothing outside can say is looked for in the text; without a usage it goes, one undo brings it back.
#[test]
fn n50_nv152_a_symbol_that_nothing_uses_goes() {
    let code = "a();\n\n// Why.\nfunction b() {\n  b();\n}\n\nexport const c = 1;\n";
    let (_project, mut rt, language) = window_of(TestProject::new(), code, Answers::default());
    put_caret(&mut rt, code.find("b()").unwrap());
    press_keys(&mut rt, "cmd-delete");
    until_asked(&mut rt, "Safe Delete");
    assert_eq!(text(&rt), code);
    click(&mut rt, CONFIRM_ID);
    until_text(&mut rt, "a();\n\nexport const c = 1;\n");
    let asked = language.asked();
    assert!(!asked.iter().any(|it| it.contains("Usages")), "{asked:?}");
    until_no_dialog(&mut rt);
    press_keys(&mut rt, "cmd-z");
    until_text(&mut rt, code);
}

/// NV-152: the server knows who says an exported symbol. An import that nothing needs goes with it; a real usage keeps
/// it until the person says so.
#[test]
fn n50_nv152_a_symbol_that_is_used_is_not_deleted_at_once() {
    let code = "export const it = 1;\nexport const c = 2;\n";
    let imports = "import { it, c } from './a';\nc;\n";
    let uses = "import { it } from './a';\nit;\n";
    let project = TestProject::new()
        .settings("[editor]\nautosave = false\n")
        .file("src/b.ts", imports)
        .file("src/d.ts", uses);
    let place = |path: &str, text: &str, number: usize| {
        let (at, _) = text.match_indices("it").nth(number).unwrap();
        Location {
            path: path.into(),
            range: Range::new(position(text, at), position(text, at + 2)),
        }
    };
    let own = place(FILE, code, 0);
    let of_an_import = place("src/b.ts", imports, 0);
    // The `it` of `import { it }`, then the statement.
    let real = [place("src/d.ts", uses, 0), place("src/d.ts", uses, 1)];
    let mut all = vec![own.clone(), of_an_import.clone()];
    all.extend(real);
    let answers = Answers {
        places: vec![(Target::Usages, all)],
        ..Answers::default()
    };
    let (project, mut rt, language) = window_of(project, code, answers);
    put_caret(&mut rt, code.find("it").unwrap());
    press_keys(&mut rt, "cmd-delete");
    until_asked(&mut rt, "Safe Delete");
    click(&mut rt, CONFIRM_ID);
    until_asked(&mut rt, "Usages Detected");
    let lines = element_text(&rt, LINES_ID).unwrap_or_default();
    assert!(lines.contains("src/d.ts:2"), "{lines}");
    assert!(!lines.contains("src/b.ts"), "its import goes: {lines}");
    press(&mut rt, Key::Escape);
    until_no_dialog(&mut rt);
    assert_eq!(text(&rt), code);

    language.says(|answers| answers.places = vec![(Target::Usages, vec![own, of_an_import])]);
    press_keys(&mut rt, "cmd-delete");
    until_asked(&mut rt, "Safe Delete");
    click(&mut rt, CONFIRM_ID);
    until_text(&mut rt, "export const c = 2;\n");
    wait_until(&mut rt, "the import on the disk", |_| {
        disk(&project, "src/b.ts") == "import { c } from './a';\nc;\n"
    });
    assert_eq!(disk(&project, "src/d.ts"), uses);
}

/// NV-152: with nothing at the caret that could go nobody is asked.
#[test]
fn n50_what_cannot_be_deleted_is_said() {
    let code = "function a(b) { return b; }\n";
    let (_project, mut rt, _language) = window_of(TestProject::new(), code, Answers::default());
    put_caret(&mut rt, code.find('b').unwrap());
    press_keys(&mut rt, "cmd-delete");
    let said = "Nothing is declared at the caret that can be deleted by itself";
    wait_until(&mut rt, said, |s| {
        s.editor.language.tools.note() == Some(said)
    });
    assert_eq!(title(&rt.state), None);
}

/// NV-151: the copy has the new name inside, names the other files from where it is, and opens.
#[test]
fn n50_nv151_a_copy_has_a_name_and_a_directory_of_its_own() {
    let service = "import { user } from './user';\n\nexport class CartService {\n  a = user;\n}\n";
    let project = project().file("src/cart.service.ts", service);
    let mut rt = window(&project);
    open(&mut rt, "src/cart.service.ts");
    press_keys(&mut rt, "f5");
    until_asked(&mut rt, "Copy");
    let form = rt.state.editor.parts.refactor.form.as_ref().unwrap();
    let edit = &form.fields[0].edit;
    assert_eq!(edit.text, "cart.service.ts");
    assert_eq!((edit.anchor, edit.focus), (0, "cart.service".len()));

    // The file is there: the disk says so, and the person types on.
    press(&mut rt, Key::Enter);
    wait_until(&mut rt, "the error", |s| {
        let form = s.editor.parts.refactor.form.as_ref();
        form.is_some_and(|form| form.error.is_some())
    });
    settle(&mut rt, 2);
    let error = element_text(&rt, ERROR_ID).unwrap_or_default();
    assert!(error.contains("this name"), "{error}");
    press_keys(&mut rt, "cmd-a");
    typed(&mut rt, "wish.service.ts");
    click(&mut rt, &field_key(1));
    press_keys(&mut rt, "cmd-a");
    typed(&mut rt, "src/wish");
    click(&mut rt, CONFIRM_ID);
    wait_until(&mut rt, "the copy is open", |s| {
        let front = s.editor.front();
        front.is_some_and(|tab| tab.name == "src/wish/wish.service.ts")
    });
    let copy = service
        .replace("./user'", "../user'")
        .replace("CartService", "WishService");
    until_text(&mut rt, &copy);
    assert_eq!(disk(&project, "src/cart.service.ts"), service);
}

/// NV-151: without its tick the copy does not open; a directory keeps the names of its own files.
#[test]
fn n50_nv151_a_directory_is_copied_with_its_names() {
    let project = TestProject::new()
        .file("lib/a.ts", "import './b';\nimport '../c';\n")
        .file("lib/b.ts", "1;\n")
        .file("c.ts", "2;\n");
    let mut rt = window(&project);
    assert_eq!(ran(&mut rt, COPY_TO, of("lib")), Ok(()));
    until_asked(&mut rt, "Copy");
    assert!(rt.find(OPENS_ID).is_none(), "a directory does not open");
    typed(&mut rt, "copy");
    click(&mut rt, &field_key(1));
    press_keys(&mut rt, "cmd-a");
    typed(&mut rt, "in");
    click(&mut rt, CONFIRM_ID);
    wait_until(&mut rt, "the copy", |_| {
        disk(&project, "in/copy/a.ts") == "import './b';\nimport '../../c';\n"
    });
    assert_eq!(disk(&project, "in/copy/b.ts"), "1;\n");

    // The command of an agent and of Paste changes nothing in the copy, unless it is told to.
    let mut args = of("lib/a.ts");
    args.push(Argument::new(TO, "in/a.ts"));
    assert_eq!(ran(&mut rt, COPY_FILE, args.clone()), Ok(()));
    assert_eq!(disk(&project, "in/a.ts"), disk(&project, "lib/a.ts"));
    args[1] = Argument::new(TO, "in/d.ts");
    args.push(Argument::new(REFERENCES, Value::Boolean(true)));
    assert_eq!(ran(&mut rt, COPY_FILE, args), Ok(()));
    let changed = "import '../lib/b';\nimport '../c';\n";
    assert_eq!(disk(&project, "in/d.ts"), changed);
}

/// U10: Safe Delete of several: what names them from the others that go does not hold them, what names them from elsewhere
/// does.
#[test]
fn u10_files_that_only_name_each_other_are_deleted_together() {
    let trash = tempfile::tempdir().unwrap();
    let trashed = writes::trash_into(trash.path());
    let project = project();
    let mut rt = window(&project);
    let several = |others: &[&str]| {
        let others: Vec<String> = others.iter().map(ToString::to_string).collect();
        vec![
            Argument::new(PATH, "src/user.ts"),
            Argument::new(OTHERS, others),
        ]
    };
    assert_eq!(
        ran(&mut rt, SAFE_DELETE_FILE, several(&["src/alone.ts"])),
        Ok(())
    );
    until_asked(&mut rt, "Safe Delete");
    let words = element_text(&rt, FORM).unwrap_or_default();
    assert!(words.contains("2 files and directories"), "{words}");
    click(&mut rt, CONFIRM_ID);
    until_asked(&mut rt, "Usages Detected");
    let lines = element_text(&rt, LINES_ID).unwrap_or_default();
    assert!(lines.contains("src/main.ts:1"), "{lines}");
    assert!(!lines.contains("src/alone.ts"), "it goes too: {lines}");
    press_keys(&mut rt, "escape");
    until_no_dialog(&mut rt);
    assert!(trashed.trashed().is_empty());

    let all = several(&["src/alone.ts", "src/main.ts"]);
    assert_eq!(ran(&mut rt, SAFE_DELETE_FILE, all), Ok(()));
    until_asked(&mut rt, "Safe Delete");
    click(&mut rt, CONFIRM_ID);
    wait_until(&mut rt, "the files are in the Trash", |_| {
        trashed.trashed().len() == 3
    });
    until_no_dialog(&mut rt);
    for path in ["src/user.ts", "src/alone.ts", "src/main.ts"] {
        assert_eq!(disk(&project, path), format!("no {path}"));
    }
}
