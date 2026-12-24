//! The hint of the import and the imports that come by themselves (N24).

use rune::{Key, Runtime};
use webcyclone_core::api::{
    documents::DocumentEdits,
    languages::{CodeAction, CodeActionKind},
    settings::Settings as _,
    text::{Position, Range, TextEdit},
    values::Value,
};

use super::{error, place, publish};
use crate::{
    editor::{
        language::{
            sample::{Answers, SampleLanguage},
            tests::{answered, caret, press, put_caret, text, typed, window, window_of},
            view,
        },
        source::imports::{
            HINTS, ON_THE_FLY, REMOVE_UNUSED, SORT,
            view::{HINT, KEYS},
        },
        tests::{id_of, open},
    },
    testing::{
        TestProject, click, element, open_file, press_keys, rect, select, settle, wait_until,
    },
    window::State,
};

const FILE: &str = "src/a.ts";

/// The provider does not know the names of the text in front, and can import each from its modules.
fn unknown(rt: &mut Runtime<State>, language: &SampleLanguage, names: &[(&str, &[&str])]) {
    settle(rt, 1);
    let version = rt.state.editor.front().unwrap().version;
    let places: Vec<Range> = names.iter().map(|(name, _)| place(rt, name, 0)).collect();
    language.says(|answers| {
        answers.fixes = [("nothing".to_owned(), Vec::new())].into();
        for ((name, modules), place) in names.iter().zip(&places) {
            let fixes = modules.iter().map(|module| CodeAction {
                title: format!("Add import from \"{module}\""),
                kind: CodeActionKind::QuickFix,
                preferred: false,
                data: format!("{name} {module}"),
            });
            // Another fix of the same name is not an import.
            let spelling = CodeAction {
                title: "Change spelling to 'grey'".into(),
                kind: CodeActionKind::QuickFix,
                preferred: true,
                data: "spelling".into(),
            };
            let all = [spelling].into_iter().chain(fixes).collect();
            answers.fixes.insert(place.to_string(), all);
            for module in *modules {
                let edits = DocumentEdits {
                    path: FILE.into(),
                    version: Some(version),
                    edits: vec![TextEdit {
                        range: Range::at(Position::new(0, 0)),
                        new_text: format!("import {{ {name} }} from \"{module}\";\n\n"),
                    }],
                };
                answers
                    .edits_of
                    .insert(format!("{name} {module}"), vec![edits]);
            }
        }
    });
    let errors = places.into_iter().map(|place| error(place, "2304"));
    publish(rt, errors.collect());
    looked(rt);
}

/// Frames until the names are asked about.
fn looked(rt: &mut Runtime<State>) {
    settle(rt, 1);
    wait_until(rt, "the names are asked about", |s| {
        !s.editor.parts.source.imports.is_asking()
    });
    settle(rt, 2);
}

fn hint(rt: &Runtime<State>) -> Option<String> {
    rt.find(HINT)?;
    Some(element(rt, HINT).label.unwrap_or_default().to_string())
}

fn started(text: &str) -> (TestProject, Runtime<State>, std::sync::Arc<SampleLanguage>) {
    window(text, Answers::default())
}

/// A window where names with one source are imported by themselves.
fn on_the_fly(text: &str) -> (TestProject, Runtime<State>, std::sync::Arc<SampleLanguage>) {
    let settings = "[editor]\nunambiguous-imports-on-the-fly = true\n";
    let project = TestProject::new().settings(settings);
    window_of(project, text, Answers::default())
}

/// What the tools of the languages say at the caret.
fn note(rt: &Runtime<State>) -> Option<String> {
    rt.state.editor.language.tools.note().map(str::to_owned)
}

fn run_command(rt: &mut Runtime<State>, command: &str) {
    let project = rt.state.project.as_ref().unwrap();
    let ran = project.runner.execute_by_person(command.into(), Vec::new());
    ran.unwrap_or_else(|error| panic!("{command}: {error}"));
    settle(rt, 2);
}

fn undo(rt: &mut Runtime<State>) {
    rt.update(|s, _| {
        let id = s.editor.front.unwrap();
        s.editor.tab_mut(id).unwrap().edit.undo();
        s.editor.touched();
    });
    settle(rt, 2);
}

/// N24: an unknown name has its import over it at once, with the keys; Alt+Enter makes it in one step of undo, wherever
/// the caret is.
#[test]
fn n24_an_unknown_name_offers_its_import() {
    let (_project, mut rt, language) = started("run();\nlet x = greet();\n");
    language.forget_the_questions();
    unknown(&mut rt, &language, &[("greet", &["./b"])]);
    assert_eq!(hint(&rt).as_deref(), Some("Import greet from \"./b\""));
    let asked = language.asked();
    let question = format!("code-actions {FILE} 1:8-1:13 Some(QuickFix)");
    assert_eq!(asked, [question], "one question");
    let keys = rt.state.project.as_ref().unwrap().keymap.keymap();
    let keys = keys.shortcuts("editor.show-intentions")[0].clone();
    let said = element(&rt, KEYS).text;
    assert_eq!(said, Some(crate::tool_windows::shown_keys(&keys)));
    // Over the name, not at the caret.
    let caret_at = rect(&rt, &crate::editor::view::text_key(id_of(&rt, FILE)));
    let at = rect(&rt, HINT);
    let line = rt.state.code_font.style().line_px();
    assert!(
        at[1] + at[3] <= caret_at[1] + 2. * line + 12.,
        "{at:?} {caret_at:?}"
    );
    assert!(at[0] > caret_at[0] + 40., "at the name: {at:?}");

    press_keys(&mut rt, "alt-enter");
    answered(&mut rt);
    let done = "import { greet } from \"./b\";\n\nrun();\nlet x = greet();\n";
    assert_eq!(text(&rt), done);
    assert_eq!(caret(&rt), done.len(), "the caret stays in its line");
    assert_eq!(hint(&rt), None);
    undo(&mut rt);
    assert_eq!(text(&rt), "run();\nlet x = greet();\n");
}

/// N24: what the server says of other problems and of names it has no import for gets no hint; the hint goes with the
/// text it was about.
#[test]
fn n24_only_a_name_with_an_import_has_the_hint() {
    let (_project, mut rt, language) = started("greet();\nother();\n");
    language.says(|answers| {
        answers.actions = vec![CodeAction {
            title: "Add import from \"./b\"".into(),
            kind: CodeActionKind::QuickFix,
            preferred: false,
            data: "b".into(),
        }];
    });
    language.forget_the_questions();
    let of_a_type = place(&rt, "greet", 0);
    let call = place(&rt, "greet()", 0);
    publish(&mut rt, vec![error(of_a_type, "2322"), error(call, "2304")]);
    looked(&mut rt);
    assert_eq!((hint(&rt), language.asked().len()), (None, 0));

    unknown(&mut rt, &language, &[("greet", &[]), ("other", &["o"])]);
    let nearest = Some("Import other from \"o\"".to_owned());
    assert_eq!(hint(&rt), nearest, "the first one that has a source");
    typed(&mut rt, " ");
    settle(&mut rt, 2);
    assert_eq!(hint(&rt), None, "another text");
    language.forget_the_questions();
    settle(&mut rt, 5);
    assert_eq!(language.asked(), [""; 0], "nothing is known of it yet");
}

/// N24: with several sources Alt+Enter lists them in the order of the provider, and a press on the hint does the same.
#[test]
fn n24_several_sources_are_a_list() {
    let (_project, mut rt, language) = started("greet();\n");
    let sources: &[&str] = &["./b", "./c/d", "greeter"];
    for by_the_pointer in [false, true] {
        unknown(&mut rt, &language, &[("greet", sources)]);
        assert_eq!(hint(&rt).as_deref(), Some("Import greet from…"));
        match by_the_pointer {
            true => click(&mut rt, HINT),
            false => press_keys(&mut rt, "alt-enter"),
        }
        settle(&mut rt, 2);
        assert!(rt.find(HINT).is_none(), "the list is in its place");
        let pick = rt.state.editor.language.tools.pick().expect("a list");
        assert_eq!(pick.title, "Import greet from");
        let rows: Vec<&str> = pick.rows.iter().map(|(row, _)| row.as_str()).collect();
        assert_eq!(rows, sources);
        assert!(rt.find(view::PICK).is_some());
        press(&mut rt, Key::Down);
        press(&mut rt, Key::Enter);
        answered(&mut rt);
        assert_eq!(text(&rt), "import { greet } from \"./c/d\";\n\ngreet();\n");
        undo(&mut rt);
    }
}

/// N24: Escape closes the hint of a name for good, the next name has its own; Alt+Enter without a hint is the list of the
/// actions again.
#[test]
fn n24_escape_closes_the_hint() {
    let (_project, mut rt, language) = started("greet();\nother();\n");
    let names: [(&str, &[&str]); 2] = [("greet", &["./b"]), ("other", &["o"])];
    unknown(&mut rt, &language, &names);
    assert_eq!(hint(&rt).as_deref(), Some("Import other from \"o\""));
    press(&mut rt, Key::Escape);
    looked(&mut rt);
    assert_eq!(hint(&rt).as_deref(), Some("Import greet from \"./b\""));
    press(&mut rt, Key::Escape);
    looked(&mut rt);
    assert_eq!(hint(&rt), None);
    typed(&mut rt, " ");
    unknown(&mut rt, &language, &names);
    assert_eq!(hint(&rt), None, "not again");
    press_keys(&mut rt, "alt-enter");
    answered(&mut rt);
    let note = rt.state.editor.language.tools.note();
    assert_eq!(note, Some("No actions here"));
}

/// N24: Show Import Popups turns the hint off and on; while a list is open at the caret there is none, and a name that is
/// not in sight has none before the person comes there.
#[test]
fn n24_the_hint_has_a_switch_and_gives_way() {
    let long = format!("greet();\n{}", "run();\n".repeat(400));
    let (_project, mut rt, language) = started(&long);
    let go = |rt: &mut Runtime<State>, at: usize| {
        put_caret(rt, at);
        rt.update(|s, _| {
            let id = s.editor.front.unwrap();
            crate::editor::sight::want(&mut s.editor, id);
        });
        settle(rt, 4);
    };
    go(&mut rt, long.len());
    unknown(&mut rt, &language, &[("greet", &["./b"])]);
    assert_eq!(hint(&rt), None, "the caret is at the end of the file");
    go(&mut rt, 0);
    looked(&mut rt);
    let shown = Some("Import greet from \"./b\"".to_owned());
    assert_eq!(hint(&rt), shown);

    let toggle = |rt: &mut Runtime<State>| {
        rt.update(|s, tx| {
            crate::editor::run(s, "editor.toggle-import-hints", Vec::new(), tx);
        });
        settle(rt, 3);
        looked(rt);
    };
    toggle(&mut rt);
    let settings = rt.state.project.as_ref().unwrap().settings.clone();
    assert_eq!(settings.get(HINTS.into()), Ok(Value::Boolean(false)));
    assert_eq!(hint(&rt), None);
    toggle(&mut rt);
    assert_eq!(hint(&rt), shown);

    language.says(|answers| {
        answers.actions = vec![CodeAction {
            title: "Extract".into(),
            kind: CodeActionKind::Refactoring,
            preferred: false,
            data: "extract".into(),
        }];
    });
    rt.update(|s, _| crate::editor::language::tools::ask_actions(&mut s.editor, None));
    answered(&mut rt);
    assert!(rt.find(view::PICK).is_some());
    assert_eq!(hint(&rt), None, "the list is there");
    press(&mut rt, Key::Escape);
    settle(&mut rt, 2);
    looked(&mut rt);
    assert_eq!(hint(&rt), shown);
}

/// N24: a file of a library is not the person's: no hint, no question.
#[test]
fn n24_a_file_of_a_library_has_no_hint() {
    let library = "node_modules/lib/index.ts";
    let project = TestProject::new().file(library, "greet();\n");
    let (_project, mut rt, language) = window_of(project, "", Answers::default());
    open(&mut rt, library);
    settle(&mut rt, 2);
    language.forget_the_questions();
    unknown(&mut rt, &language, &[("greet", &["./b"])]);
    assert_eq!((hint(&rt), language.asked().len()), (None, 0));
}

/// N24: with the setting the names with one source are imported by themselves, all of them in one step of undo; one with
/// several has the hint. A name the person took back is not imported again.
#[test]
fn n24_names_with_one_source_are_imported_by_themselves() {
    let (_project, mut rt, language) = on_the_fly("");
    let names: [(&str, &[&str]); 3] = [
        ("greet", &["./b"]),
        ("other", &["o"]),
        ("many", &["m", "n"]),
    ];
    typed(&mut rt, "greet(other, many);");
    answered(&mut rt);
    press(&mut rt, Key::Escape);
    unknown(&mut rt, &language, &names);
    let code = "greet(other, many);";
    let done =
        format!("import {{ other }} from \"o\";\nimport {{ greet }} from \"./b\";\n\n{code}");
    assert_eq!(text(&rt), done, "the empty line is after the last one");
    assert_eq!(caret(&rt), done.len());
    unknown(&mut rt, &language, &names[2..]);
    assert_eq!(hint(&rt).as_deref(), Some("Import many from…"));

    undo(&mut rt);
    assert_eq!(text(&rt), code, "one step");
    unknown(&mut rt, &language, &names);
    assert_eq!(text(&rt), code, "the person does not want them");
    assert_eq!(hint(&rt).as_deref(), Some("Import many from…"));
}

/// N24: the name that is being typed waits until the caret leaves it; a file nobody typed in and the program without the
/// setting import nothing.
#[test]
fn n24_a_name_that_is_typed_is_not_imported_yet() {
    let (_project, mut rt, language) = on_the_fly("run();\n");
    let names: [(&str, &[&str]); 1] = [("greet", &["./b"])];
    typed(&mut rt, "greet");
    answered(&mut rt);
    press(&mut rt, Key::Escape);
    unknown(&mut rt, &language, &names);
    assert_eq!(text(&rt), "run();\ngreet", "the caret is at the name");
    assert_eq!(hint(&rt).as_deref(), Some("Import greet from \"./b\""));
    put_caret(&mut rt, 2);
    looked(&mut rt);
    let done = "import { greet } from \"./b\";\n\nrun();\ngreet";
    assert_eq!(text(&rt), done);

    let (_project, mut rt, language) = on_the_fly("greet();\n");
    unknown(&mut rt, &language, &names);
    assert_eq!(text(&rt), "greet();\n", "it is only read");
    let settings = rt.state.project.as_ref().unwrap().settings.clone();
    assert_eq!(settings.get(ON_THE_FLY.into()), Ok(Value::Boolean(true)));

    let (_project, mut rt, language) = started("greet();\n");
    typed(&mut rt, ";");
    unknown(&mut rt, &language, &names);
    assert_eq!(text(&rt), "greet();\n;", "off without a word of the person");
    let settings = rt.state.project.as_ref().unwrap().settings.clone();
    assert_eq!(settings.get(ON_THE_FLY.into()), Ok(Value::Boolean(false)));
}

/// N24: two names of one module do not make two lines of it: the second one waits for the text with the first.
#[test]
fn n24_names_of_one_module_come_one_after_another() {
    let (_project, mut rt, language) = on_the_fly("");
    typed(&mut rt, "greet(other);");
    answered(&mut rt);
    press(&mut rt, Key::Escape);
    let names: [(&str, &[&str]); 2] = [("greet", &["./b"]), ("other", &["./b"])];
    unknown(&mut rt, &language, &names);
    let first = "import { other } from \"./b\";\n\ngreet(other);";
    assert_eq!(text(&rt), first);
    unknown(&mut rt, &language, &names[..1]);
    assert_eq!(
        text(&rt),
        format!("import {{ greet }} from \"./b\";\n\n{first}")
    );
}

/// N25: the unused imports go and the imports are sorted by a command each: the action of the server with that name. One
/// that changes nothing says so, and so does a server without it.
#[test]
fn n25_the_imports_are_cleaned_and_sorted_apart() {
    let (_project, mut rt, language) = started("import b from 'b';\n");
    let run = |rt: &mut Runtime<State>, command: &str| {
        language.forget_the_questions();
        run_command(rt, command);
        wait_until(rt, "the provider is asked", |_| {
            !language.asked().is_empty()
        });
        answered(rt);
    };
    let version = rt.state.editor.front().unwrap().version;
    language.says(|answers| {
        let action = |title: &str| CodeAction {
            title: title.into(),
            kind: CodeActionKind::Source,
            preferred: false,
            data: title.into(),
        };
        let titles = ["Fix All", "Remove Unused Imports", "Sort Imports"];
        answers.actions = titles.map(action).to_vec();
        let edits = |edits| DocumentEdits {
            path: FILE.into(),
            version: Some(version),
            edits,
        };
        let line = Range::new(Position::new(0, 0), Position::new(1, 0));
        let removed = TextEdit {
            range: line,
            new_text: String::new(),
        };
        answers.edits_of = [
            ("Sort Imports".to_owned(), vec![edits(Vec::new())]),
            (
                "Remove Unused Imports".to_owned(),
                vec![edits(vec![removed])],
            ),
        ]
        .into();
    });
    run(&mut rt, SORT);
    let asked = [
        format!("code-actions {FILE} 0:0-0:0 Some(Source)"),
        "resolve-action Sort Imports".into(),
    ];
    assert_eq!(language.asked(), asked);
    assert_eq!(note(&rt).as_deref(), Some("The imports are in order"));
    run(&mut rt, REMOVE_UNUSED);
    assert_eq!(text(&rt), "");

    language.says(|answers| answers.actions.truncate(1));
    run(&mut rt, SORT);
    let refused = "Sort Imports: the language server of this file cannot do it";
    assert_eq!(note(&rt).as_deref(), Some(refused));
}

const LIBRARY: &str =
    "import { near } from './near';\n\nexport const limit = 1;\nnear(limit);\nnear();\n";

/// Copies a part of the library file and pastes it into another file; gives the text of that one before and after.
fn carried(project: TestProject, piece: &str, keys: &str) -> (String, String, Runtime<State>) {
    let project = project.file("src/lib/a.ts", LIBRARY);
    let (_project, mut rt, _language) = window_of(project, "run();\n", Answers::default());
    rt.use_clipboard(&rune::clipboard::memory());
    open_file(&mut rt, "src/lib/a.ts");
    let start = LIBRARY.find(piece).unwrap();
    select(&mut rt, start..start + piece.len());
    settle(&mut rt, 1);
    press_keys(&mut rt, keys);
    settle(&mut rt, 2);
    open(&mut rt, FILE);
    put_caret(&mut rt, "run();\n".len());
    press_keys(&mut rt, "cmd-v");
    settle(&mut rt, 3);
    let after = text(&rt);
    let at = caret(&rt);
    assert_eq!(
        &after[at - piece.len()..at],
        piece,
        "the caret is after the piece"
    );
    undo(&mut rt);
    (text(&rt), after, rt)
}

/// N24: a piece of another file brings its imports, in the step of undo of the paste, copied or cut; the setting turns it
/// off, and a piece of the file itself brings nothing.
#[test]
fn n24_a_pasted_piece_brings_its_imports() {
    let with = "import { near } from './lib/near';\nimport { limit } from './lib/a';\n\nrun();\n";
    for keys in ["cmd-c", "cmd-x"] {
        let (before, after, _rt) = carried(TestProject::new(), "near(limit);", keys);
        assert_eq!(after, format!("{with}near(limit);"), "{keys}");
        assert_eq!(before, "run();\n", "one step");
    }
    let off = TestProject::new().settings("[editor]\nimports-on-paste = false\n");
    let (_, after, _rt) = carried(off, "near(limit);", "cmd-c");
    assert_eq!(after, "run();\nnear(limit);");

    let (_project, mut rt, _language) = started(LIBRARY);
    rt.use_clipboard(&rune::clipboard::memory());
    select(&mut rt, 0..LIBRARY.len());
    press_keys(&mut rt, "cmd-c");
    put_caret(&mut rt, LIBRARY.len());
    press_keys(&mut rt, "cmd-v");
    settle(&mut rt, 3);
    assert_eq!(text(&rt), LIBRARY.repeat(2));
}
