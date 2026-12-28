//! The tests of the postfix templates and the live ones in the window (E47, E48, docs/decisions/0181).

use std::{path::Path, sync::Arc};

use rune::{Key, Runtime};
use webcyclone_core::api::{
    commands::Argument,
    languages::{CompletionDetails, CompletionItem, HoverText, Location, SymbolKind, Target},
    text::{Position, Range},
};

use super::{
    live::{EDIT_FILE, INSERT, NAME, SAVE_AS, SURROUND},
    matching::TYPE_MATCHING,
    own::unit_of,
    tests::{items, of, shift, undo, with_caret},
    user,
};
use crate::{
    editor::{
        language::{
            sample::{Answers, SampleLanguage},
            tests::{answered, labels, press, put_caret, shown, text, typed, window, window_of},
            view,
        },
        templates::file::NEW_FILE,
        tests::run,
    },
    palettes::Kind,
    testing::{TestProject, press_keys, select, settle, type_text, wait_until},
    window::State,
};

/// The step of the indentation of the document in front.
fn unit(rt: &Runtime<State>) -> String {
    unit_of(rt.state.editor.front().unwrap())
}

/// A project whose person has these templates.
fn with_templates(toml: &str) -> TestProject {
    let project = TestProject::new();
    let file = user::path(project.paths().config_dir());
    std::fs::write(file, toml).expect("the templates are written");
    project
}

fn until_read(rt: &mut Runtime<State>, live: usize, postfix: usize) {
    wait_until(rt, "the templates of the person are read", |s| {
        let own = &s.editor.parts.completion.user.templates;
        own.live.len() == live && own.postfix.len() == postfix
    });
}

/// E47: the postfix templates come after the names of the provider, the beginning of a name finds them, Enter turns the
/// expression into the code with its places to fill in, in one step of undo.
#[test]
fn e47_the_list_has_the_postfix_templates_after_the_names() {
    let answers = items(&[
        ("name", SymbolKind::Property),
        ("icon", SymbolKind::Property),
    ]);
    let (_project, mut rt, _language) = window("user", answers);
    typed(&mut rt, ".");
    answered(&mut rt);
    let all = labels(&rt);
    assert_eq!(all[..2], ["icon", "name"], "the names are first");
    for name in ["if", "const", "return", "log"] {
        assert!(all.iter().any(|label| label == name), "{name}: {all:?}");
    }
    typed(&mut rt, "con");
    answered(&mut rt);
    // A name of the provider may have the letters inside, a template begins with them: not `function`.
    assert_eq!(labels(&rt), ["const", "icon"]);
    let code = shown(&rt, view::DOCUMENTATION);
    assert!(code.contains("const"), "{code}");
    press(&mut rt, Key::Enter);
    assert_eq!(text(&rt), "const user1 = user;");
    typed(&mut rt, "me");
    // Escape closes this list; without one it would end the way through the places.
    answered(&mut rt);
    assert_eq!(labels(&rt), ["name"]);
    press(&mut rt, Key::Escape);
    press(&mut rt, Key::Tab);
    assert_eq!(text(&rt), "const me = user;");
    undo(&mut rt);
    undo(&mut rt);
    assert_eq!(text(&rt), "user.con", "one step for the template");
}

/// E47: the name that is typed whole is expanded by Tab without the list; in a string, in the middle of a name and with
/// the setting off Tab is the field's.
#[test]
fn e47_tab_expands_the_name_that_is_typed_whole() {
    let (_project, mut rt, _language) = window("a > b.if", Answers::default());
    press(&mut rt, Key::Tab);
    let step = unit(&rt);
    assert_eq!(with_caret(&rt), format!("if (a > b) {{\n{step}|\n}}"));

    for (code, at) in [("'a.if'", 5), ("a.iffy", 4), ("a.nothing", 9), (".if", 3)] {
        let (_project, mut rt, _language) = window(code, Answers::default());
        put_caret(&mut rt, at);
        press(&mut rt, Key::Tab);
        assert!(!text(&rt).contains("if ("), "{code}: {}", text(&rt));
    }

    let off = TestProject::new().settings("[editor]\npostfix-completion = false\n");
    let (_project, mut rt, _language) = window_of(off, "a.if", Answers::default());
    press(&mut rt, Key::Tab);
    assert!(text(&rt).starts_with("a.if"), "{}", text(&rt));
    typed(&mut rt, ";a.");
    answered(&mut rt);
    assert_eq!(labels(&rt), [""; 0], "nor are they in the list");
}

/// E47: the key that expands is the one of the setting.
#[test]
fn e47_the_key_of_the_setting_expands() {
    for (key, press_it) in [("space", Key::Text(" ".into())), ("enter", Key::Enter)] {
        let settings = format!("[editor]\npostfix-key = \"{key}\"\n");
        let project = TestProject::new().settings(&settings);
        let (_project, mut rt, _language) = window_of(project, "a.not", Answers::default());
        press(&mut rt, Key::Tab);
        assert!(text(&rt).starts_with("a.not"), "{key}: Tab is not the key");
        undo(&mut rt);
        put_caret(&mut rt, "a.not".len());
        press(&mut rt, press_it);
        assert_eq!(with_caret(&rt), "!a|", "{key}");
    }
}

/// E47: the postfix templates of the person are in the list and by Tab; one with a name of the program takes its place.
#[test]
fn e47_the_person_has_postfix_templates_of_their_own() {
    let project = with_templates(
        "[[postfix]]\nname = \"json\"\ntext = \"JSON.stringify($EXPR$)\"\n\
         [[postfix]]\nname = \"log\"\ntext = \"logger.info($EXPR$);\"\ntakes = \"statement\"\n",
    );
    let (_project, mut rt, _language) = window_of(project, "x = a.json", Answers::default());
    until_read(&mut rt, 0, 2);
    press(&mut rt, Key::Tab);
    assert_eq!(with_caret(&rt), "x = JSON.stringify(a)|");
    typed(&mut rt, ";\nb.lo");
    answered(&mut rt);
    assert_eq!(labels(&rt), ["log"], "once");
    press(&mut rt, Key::Enter);
    assert_eq!(text(&rt), "x = JSON.stringify(a);\nlogger.info(b);");
}

/// E48: the abbreviation and Tab give the code; a variable is typed at all of its places at once, Tab and Enter go
/// through the variables and to the end.
#[test]
fn e48_the_abbreviation_and_tab_give_the_code() {
    let (_project, mut rt, _language) = window("", Answers::default());
    typed(&mut rt, "fori");
    press(&mut rt, Key::Tab);
    let step = unit(&rt);
    let code = |index: &str, limit: &str, body: &str| {
        format!("for (let {index} = 0; {index} < {limit}; {index}++) {{\n{step}{body}\n}}")
    };
    assert_eq!(text(&rt), code("i", "count", ""));
    typed(&mut rt, "row");
    assert_eq!(text(&rt), code("row", "count", ""));
    press(&mut rt, Key::Tab);
    shift(&mut rt, Key::Tab);
    typed(&mut rt, "at");
    assert_eq!(text(&rt), code("at", "count", ""), "back to the first one");
    press(&mut rt, Key::Tab);
    typed(&mut rt, "9");
    press(&mut rt, Key::Enter);
    assert_eq!(with_caret(&rt), code("at", "9", "|"));
    press(&mut rt, Key::Enter);
    assert_ne!(
        text(&rt),
        code("at", "9", ""),
        "the key is the field's again"
    );

    // Not where a statement does not begin, nor in a comment.
    for code in ["a = fori", "// fori", "xfori", "fori|t"] {
        let at = code.find('|').unwrap_or(code.len());
        let (_project, mut rt, _language) = window(&code.replace('|', ""), Answers::default());
        put_caret(&mut rt, at);
        press(&mut rt, Key::Tab);
        assert!(!text(&rt).contains("for ("), "{code}");
    }
}

/// E48: Tab takes the template over a list that opened by itself; in a list that the person asked for or moved in it
/// takes the chosen item.
#[test]
fn e48_tab_takes_the_template_over_an_untouched_list() {
    let names = items(&[
        ("forit", SymbolKind::Variable),
        ("foritem", SymbolKind::Variable),
    ]);
    let (_project, mut rt, _language) = window("", names.clone());
    typed(&mut rt, "fori");
    answered(&mut rt);
    assert_eq!(
        labels(&rt),
        ["forit", "foritem", "fori"],
        "it is the last one"
    );
    press(&mut rt, Key::Tab);
    assert!(text(&rt).starts_with("for (let i"), "{}", text(&rt));

    let (_project, mut rt, _language) = window("", names.clone());
    typed(&mut rt, "fori");
    answered(&mut rt);
    press(&mut rt, Key::Down);
    press(&mut rt, Key::Tab);
    assert_eq!(text(&rt), "foritem");

    let (_project, mut rt, _language) = window("fori", names);
    press_keys(&mut rt, "ctrl-shift-space");
    answered(&mut rt);
    press(&mut rt, Key::Tab);
    assert_eq!(text(&rt), "forit");
}

/// E48: Cmd+J lists the templates of the language with what they are; letters choose among them, Enter puts one.
#[test]
fn e48_the_list_of_the_templates() {
    let (_project, mut rt, _language) = window("", items(&[("item", SymbolKind::Variable)]));
    press_keys(&mut rt, "cmd-j");
    settle(&mut rt, 2);
    let all = labels(&rt);
    assert!(
        all.contains(&"fori".into()) && all.contains(&"try".into()),
        "{all:?}"
    );
    assert!(!all.contains(&"rafce".into()), "another language: {all:?}");
    typed(&mut rt, "it");
    settle(&mut rt, 1);
    assert_eq!(
        labels(&rt),
        ["itar", "iter", "itin"],
        "no names of the provider"
    );
    press(&mut rt, Key::Down);
    press(&mut rt, Key::Enter);
    let step = unit(&rt);
    assert_eq!(
        text(&rt),
        format!("for (const item of items) {{\n{step}\n}}")
    );

    let (_project, mut rt, _language) = window("zzz", Answers::default());
    run(&rt, INSERT, Vec::new());
    wait_until(&mut rt, "the note", |s| {
        s.editor.language.tools.note().is_some()
    });
}

/// E48: Alt+Cmd+J goes around the selection with its indentation, or around the line of the caret.
#[test]
fn e48_a_template_goes_around_the_selection() {
    let code = "{\n  one();\n  two();\n}";
    let (_project, mut rt, _language) = window(code, Answers::default());
    let step = unit(&rt);
    let start = code.find("one").unwrap();
    select(&mut rt, start..code.len() - 1);
    press_keys(&mut rt, "alt-cmd-j");
    settle(&mut rt, 2);
    assert_eq!(labels(&rt), ["fn", "if", "try"]);
    press(&mut rt, Key::Down);
    press(&mut rt, Key::Enter);
    assert_eq!(
        text(&rt),
        format!("{{\n  if (true) {{\n  {step}one();\n  {step}two();\n  }}\n}}")
    );

    let (_project, mut rt, _language) = window("one();\ntwo();", Answers::default());
    // This text says nothing about its indents.
    let step = unit(&rt);
    press_keys(&mut rt, "alt-cmd-j");
    settle(&mut rt, 2);
    press(&mut rt, Key::Down);
    press(&mut rt, Key::Enter);
    assert_eq!(text(&rt), format!("one();\nif (true) {{\n{step}two();\n}}"));
    // The indentation of the line stays before the template.
    let (_project, mut rt, _language) = window("{\n  two();\n}", Answers::default());
    let step = unit(&rt);
    put_caret(&mut rt, "{\n  two".len());
    press_keys(&mut rt, "alt-cmd-j");
    settle(&mut rt, 2);
    press(&mut rt, Key::Down);
    press(&mut rt, Key::Enter);
    assert_eq!(
        text(&rt),
        format!("{{\n  if (true) {{\n  {step}two();\n  }}\n}}")
    );
    // What the templates go around is a range of the text as it was: a letter closes the list, it does not choose.
    let (_project, mut rt, _language) = window("a = b", Answers::default());
    press_keys(&mut rt, "alt-cmd-j");
    settle(&mut rt, 2);
    assert_eq!(labels(&rt), ["fn", "if", "try"]);
    typed(&mut rt, "f");
    answered(&mut rt);
    assert_eq!(labels(&rt), [""; 0]);

    let (_project, mut rt, _language) = window("one();\ntwo();", Answers::default());
    select(&mut rt, 0..3);
    run(&rt, SURROUND, Vec::new());
    wait_until(&mut rt, "the list", |s| {
        !s.editor.language.completion_labels().is_empty()
    });
    typed(&mut rt, "i");
    settle(&mut rt, 1);
    assert!(text(&rt).starts_with("i();"), "{}", text(&rt));
    press(&mut rt, Key::Enter);
    assert!(!text(&rt).contains("if (true) {\nif"), "{}", text(&rt));
}

/// E48: the templates of the person are read from their file and again when it changes, with the values of the functions;
/// what is wrong in the file is said and the rest of it stays.
#[test]
fn e48_the_person_has_templates_of_their_own() {
    let project = with_templates(
        "[[template]]\nname = \"todo\"\ntext = \"// TODO($WHO$, $FILE$): $END$\"\n\
         variables = { WHO = \"user()\", FILE = \"fileName()\" }\n\
         [[template]]\nname = \"fori\"\ntext = \"for own\"\n",
    );
    let (project, mut rt, _language) = window_of(project, "", Answers::default());
    until_read(&mut rt, 2, 0);
    typed(&mut rt, "todo");
    press(&mut rt, Key::Tab);
    let name = rt.state.editor.front().unwrap().title().to_owned();
    let done = format!("// TODO({}, {name}): |", user::name());
    assert_eq!(with_caret(&rt), done);

    let file = user::path(project.paths().config_dir());
    std::fs::write(
        &file,
        "[[template]]\nname = \"fori\"\ntext = \"for own\"\n[[template]]\nname = 1\ntext = \"x\"\n",
    )
    .unwrap();
    until_read(&mut rt, 1, 0);
    let errors = &rt.state.editor.parts.completion.user.templates.errors;
    assert_eq!(errors.len(), 1, "{errors:?}");
    assert!(
        errors[0].place.contains("live-templates.toml, line 5"),
        "{errors:?}"
    );
    typed(&mut rt, "\nfori");
    press(&mut rt, Key::Tab);
    assert!(text(&rt).ends_with("\nfor own"), "{}", text(&rt));

    std::fs::remove_file(&file).unwrap();
    until_read(&mut rt, 0, 0);
}

/// E48: Save as Live Template asks for the abbreviation, says why one is not good, and puts the selection into the file
/// after what the person has there; the template works at once.
#[test]
fn e48_the_selection_is_saved_as_a_template() {
    let mine = "# mine\n[[template]]\nname = \"old\"\ntext = \"old\"";
    let code = "if (a) {\n    cost($1);\n}\n";
    let (project, mut rt, _language) = window_of(with_templates(mine), code, Answers::default());
    until_read(&mut rt, 1, 0);
    select(&mut rt, 0..code.len());
    run(&rt, SAVE_AS, Vec::new());
    let asks = |rt: &mut Runtime<State>| {
        wait_until(rt, "the field", |s| {
            let open = s.palettes.open.as_ref();
            open.is_some_and(|open| open.kind == Kind::Prompt)
        });
        settle(rt, 2);
    };
    asks(&mut rt);
    for wrong in ["two words", "old"] {
        type_text(&mut rt, wrong);
        press(&mut rt, Key::Enter);
        settle(&mut rt, 2);
        asks(&mut rt);
        assert_eq!(
            rt.state.editor.parts.completion.user.templates.live.len(),
            1
        );
        // What was typed is still there, to be corrected.
        for _ in wrong.chars() {
            press(&mut rt, Key::Backspace);
        }
    }
    type_text(&mut rt, "cost");
    press(&mut rt, Key::Enter);
    until_read(&mut rt, 2, 0);
    let file = user::path(project.paths().config_dir());
    let written = std::fs::read_to_string(file).unwrap();
    assert!(written.starts_with(&format!("{mine}\n")), "{written}");
    let own = &rt.state.editor.parts.completion.user.templates.live;
    assert_eq!(own[1].template, "if (a) {\n\tcost($$1);\n}");

    put_caret(&mut rt, code.len());
    typed(&mut rt, "cost");
    press(&mut rt, Key::Tab);
    assert_eq!(text(&rt), format!("{code}{}", code.trim_end()));

    // Without code there is nothing to save, and the field of the name does not come.
    let (_project, mut rt, _language) = window("", Answers::default());
    let args = vec![Argument::new("text", "name")];
    run(&rt, SAVE_AS, args);
    settle(&mut rt, 3);
    assert!(rt.state.palettes.open.is_none(), "{NAME}");
}

/// E48: Edit Live Templates makes the file with an example and opens it in the window; one that is there stays as it is.
#[test]
fn e48_the_file_of_the_templates_opens() {
    for mine in [None, Some("# mine\n")] {
        let project = mine.map_or_else(TestProject::new, with_templates);
        let (project, mut rt, _language) = window_of(project, "", Answers::default());
        run(&rt, EDIT_FILE, Vec::new());
        let file = user::path(project.paths().config_dir());
        wait_until(&mut rt, "the file opens", |s| {
            let front = s.editor.front();
            front.is_some_and(|tab| Path::new(&tab.name) == file)
        });
        let text = std::fs::read_to_string(file).unwrap();
        assert_eq!(text, mine.unwrap_or(NEW_FILE));
    }
}

const PARENT: &str = "export class Base<T> {
  protected area(scale = 1, ...rest: T[]): Promise<T> { return load(); }
  stop(): void {}
  size = 1;
}
";

/// The class `A` in front, whose parent `Base` is in `src/base.ts`, the caret in its body.
fn child(settings: &str, inside: &str) -> (TestProject, Runtime<State>, Arc<SampleLanguage>) {
    let name = PARENT.find("Base").unwrap() as u32;
    let mut answers = items(&[
        ("area", SymbolKind::Method),
        ("areas", SymbolKind::Variable),
    ]);
    let place = Location {
        path: "src/base.ts".into(),
        range: Range::new(Position::new(0, name), Position::new(0, name + 4)),
    };
    answers.places = vec![(Target::Declaration, vec![place])];
    let project = TestProject::new()
        .file("src/base.ts", PARENT)
        .settings(settings);
    let code = format!("class A extends Base<number> {{\n  {inside}\n}}\n");
    let opened = window_of(project, &code, answers);
    let (project, mut rt, language) = opened;
    put_caret(&mut rt, code.len() - "\n}\n".len());
    (project, rt, language)
}

/// E46: the name of a method of the parent gives its signature with the types of the child and a call of the parent, in
/// the place of the bare name of the provider, in one step of undo.
#[test]
fn e46_a_method_of_the_parent_goes_in_whole() {
    let (_project, mut rt, _language) = child("", "");
    let before = text(&rt);
    typed(&mut rt, "ar");
    answered(&mut rt);
    assert_eq!(labels(&rt), ["area", "areas"], "the method is there once");
    let row = shown(&rt, &view::item_key(0));
    assert!(
        row.contains("(scale = 1, ...rest: number[]): Promise<number>") && row.contains("Base"),
        "{row}"
    );
    press(&mut rt, Key::Enter);
    let step = unit(&rt);
    let method = format!(
        "protected area(scale = 1, ...rest: number[]): Promise<number> {{\n  {step}return super.area(scale, \
         ...rest);\n  }}"
    );
    assert_eq!(
        text(&rt),
        before.replace("  \n}", &format!("  {method}\n}}"))
    );
    undo(&mut rt);
    assert_eq!(text(&rt), before.replace("  \n}", "  ar\n}"), "one step");
}

/// E46: what the class has already is not offered, nor is anything in a method or with the setting off; a method comes
/// also when the provider has nothing.
#[test]
fn e46_only_what_the_class_does_not_have_is_offered() {
    let details = |rt: &Runtime<State>| shown(rt, &view::item_key(0));
    let (_project, mut rt, _language) = child("", "area() {}\n  ");
    typed(&mut rt, "ar");
    answered(&mut rt);
    assert!(!details(&rt).contains("scale"), "{}", details(&rt));

    let (_project, mut rt, language) = child("", "go() { ");
    typed(&mut rt, "ar");
    answered(&mut rt);
    assert!(!details(&rt).contains("scale"), "{}", details(&rt));
    let asked = language.asked();
    assert!(
        !asked.iter().any(|it| it.starts_with("locate")),
        "{asked:?}"
    );

    let off = "[editor]\ncompletion-method-bodies = false\n";
    let (_project, mut rt, _language) = child(off, "");
    typed(&mut rt, "ar");
    answered(&mut rt);
    assert!(!details(&rt).contains("scale"), "{}", details(&rt));

    let (_project, mut rt, _language) = child("", "");
    typed(&mut rt, "sto");
    answered(&mut rt);
    assert_eq!(labels(&rt), ["stop"], "the provider has none");
    press(&mut rt, Key::Enter);
    assert!(text(&rt).contains("stop(): void {"), "{}", text(&rt));
    assert!(text(&rt).contains("super.stop();"), "{}", text(&rt));
}

/// E46: Escape before the methods are known: they do not open the list again.
#[test]
fn e46_a_closed_list_stays_closed() {
    let (_project, mut rt, language) = child("", "");
    typed(&mut rt, "a");
    language.hold();
    typed(&mut rt, "r");
    settle(&mut rt, 2);
    press(&mut rt, Key::Escape);
    language.release();
    answered(&mut rt);
    settle(&mut rt, 5);
    assert_eq!(labels(&rt), [""; 0]);
}

/// The labels that stay after Type-Matching Completion at the end of the code, in a project with `zoo.ts`.
fn that_fit(code: &str, answers: Answers) -> Vec<String> {
    let project = TestProject::new().file("zoo.ts", ZOO);
    let (_project, mut rt, _language) = window_of(project, code, answers);
    run(&rt, TYPE_MATCHING, Vec::new());
    wait_until(&mut rt, "the names that fit, or the note", |s| {
        !s.editor.language.completion_labels().is_empty()
            || s.editor.language.tools.note().is_some()
    });
    labels(&rt)
}

const ZOO: &str = "export class Animal {}\nexport interface Keeps<T> { it: T }\n\
                   export class Dog extends Animal {}\nexport class Puppy extends Dog implements Keeps<string> {}\n\
                   export class Box<T> implements Keeps<T> {}\n";

fn said(words: &str) -> HoverText {
    HoverText {
        contents: format!("```ts\n{words}\n```"),
        range: None,
    }
}

fn known(label: &str, detail: &str) -> CompletionItem {
    CompletionItem {
        detail: Some(detail.into()),
        ..of(label, SymbolKind::Constant)
    }
}

/// E44: a member after a dot is known from the details that the provider has of the item.
#[test]
fn e44_the_members_after_a_dot_are_asked_for_their_details() {
    let member = |label: &str, kind| CompletionItem {
        data: label.into(),
        ..of(label, kind)
    };
    let details = |(label, detail): (&str, &str)| {
        let details = CompletionDetails {
            detail: Some(detail.into()),
            documentation: None,
            additional_edits: Vec::new(),
        };
        (label.to_owned(), details)
    };
    let answers = Answers {
        completion: vec![
            member("name", SymbolKind::Property),
            member("age", SymbolKind::Property),
            member("say", SymbolKind::Method),
            member("other", SymbolKind::Property),
        ],
        details: [
            ("name", "(property) User.name: string"),
            ("age", "(property) User.age: number"),
            ("say", "(method) User.say(): string"),
        ]
        .map(details)
        .into(),
        // Of the name in the text, not of the member.
        hover: Some(said("const name: number")),
        ..Answers::default()
    };
    let code = "const name = 1;\nconst a: string = user?.pet.";
    assert_eq!(that_fit(code, answers), ["name", "say"]);
}

/// E44: an alias is what it stands for, at the place and at the name.
#[test]
fn e44_an_alias_is_what_it_stands_for() {
    let answers = |completion, at: &str| Answers {
        completion,
        hover_at: [(at.to_owned(), said("type Id = string | number"))].into(),
        ..Answers::default()
    };
    let items = vec![
        known("title", "const title: string"),
        known("key", "const key: Id"),
        known("flag", "const flag: boolean"),
    ];
    let fit = that_fit("const a: Id = ", answers(items.clone(), "0:9"));
    assert_eq!(fit, ["key", "title"]);
    let code = "let id: Id;\nconst a: string | number | null = ";
    assert_eq!(that_fit(code, answers(items, "0:8")), ["key", "title"]);
}

/// E44: a class and an interface fit where a parent of theirs is expected, whichever file declares them: the place of the
/// type of a name, or of the name of the type, comes from the provider.
#[test]
fn e44_a_child_fits_where_its_parent_is_expected() {
    let at = |line, name: &str| {
        let text = ZOO.lines().nth(line).expect("a line");
        let character = u32::try_from(text.find(name).expect("the name")).expect("short");
        let start = Position::new(u32::try_from(line).expect("short"), character);
        vec![Location {
            path: "zoo.ts".into(),
            range: Range { start, end: start },
        }]
    };
    let answers = |target, places| Answers {
        completion: vec![
            // Of the same type, but nothing in the text says where it is.
            known("afar", "const afar: Puppy"),
            of("rex", SymbolKind::Constant),
            known("cat", "const cat: Cat"),
            known("nobody", "const nobody: Animal | undefined"),
        ],
        hover_at: [("1:6".to_owned(), said("const rex: Puppy"))].into(),
        places: vec![(target, places)],
        ..Answers::default()
    };
    let make = "import { make } from './zoo';\nconst rex = make();\n";
    for expected in ["Animal", "Dog | null", "Keeps<string>", "Puppy"] {
        let code = format!("{make}const a: {expected} = ");
        let fit = that_fit(&code, answers(Target::TypeDefinition, at(3, "Puppy")));
        // The one that stands in the text; the other one also where its type is written.
        assert!(
            fit.iter().any(|label| label == "rex"),
            "{expected}: {fit:?}"
        );
        let is_written = expected == "Puppy";
        assert_eq!(
            fit.iter().any(|label| label == "afar"),
            is_written,
            "{expected}"
        );
        assert_eq!(
            fit.len(),
            1 + usize::from(is_written),
            "{expected}: {fit:?}"
        );
    }
    for expected in ["Keeps<number>", "Cat[]"] {
        let code = format!("{make}const a: {expected} = ");
        let fit = that_fit(&code, answers(Target::TypeDefinition, at(3, "Puppy")));
        assert_eq!(fit, [""; 0], "{expected}");
    }
    // The type is not where the name of it is said to be.
    let code = format!("{make}const a: Animal = ");
    let fit = that_fit(&code, answers(Target::TypeDefinition, at(2, "Dog")));
    assert_eq!(fit, [""; 0]);
    // The provider does not know the place of a type of a name, but the name of the type is in the text.
    let code = "import { Puppy } from './zoo';\nlet rex: Puppy;\nconst a: Animal = ";
    let answers = Answers {
        hover_at: [("1:4".to_owned(), said("let rex: Puppy"))].into(),
        ..answers(Target::Declaration, at(3, "Puppy"))
    };
    assert_eq!(that_fit(code, answers), ["afar", "rex"]);
    // The arguments of the child are the ones of the parent.
    for (expected, does) in [("Keeps<string>", true), ("Keeps<number>", false)] {
        let import = "import { Box } from './zoo';\nlet box: Box<string>;\n";
        let answers = Answers {
            completion: vec![known("box", "let box: Box<string>")],
            places: vec![(Target::Declaration, at(4, "Box"))],
            ..Answers::default()
        };
        let fit = that_fit(&format!("{import}const a: {expected} = "), answers);
        assert_eq!(fit.len(), usize::from(does), "{expected}");
    }
}

/// E44: the names of the type that the place expects stay: by their type, by what a function gives, by the words of the
/// provider about a name of the text; the second press of the keys of the completion does it too.
#[test]
fn e44_only_what_fits_the_type_is_offered() {
    let detail = |label: &str, kind, detail: &str| CompletionItem {
        detail: Some(detail.into()),
        ..of(label, kind)
    };
    let answers = Answers {
        completion: vec![
            detail("title", SymbolKind::Property, "(property) title: string"),
            detail("size", SymbolKind::Property, "(property) size: number"),
            detail("read", SymbolKind::Function, "function read(): string"),
            detail("count", SymbolKind::Function, "function count(): number"),
            of("local", SymbolKind::Constant),
            of("nowhere", SymbolKind::Constant),
            of("true", SymbolKind::Keyword),
        ],
        hover: Some(HoverText {
            contents: "```ts\nconst local: string\n```".into(),
            range: None,
        }),
        ..Answers::default()
    };
    let code = "const local = \"\";\nconst a: string = ";
    let (_project, mut rt, _language) = window(code, answers.clone());
    run(&rt, TYPE_MATCHING, Vec::new());
    wait_until(&mut rt, "the names that fit", |s| {
        !s.editor.language.completion_labels().is_empty()
    });
    assert_eq!(labels(&rt), ["local", "read", "title"]);
    typed(&mut rt, "ti");
    settle(&mut rt, 1);
    assert_eq!(labels(&rt), ["title"]);
    press(&mut rt, Key::Enter);
    assert_eq!(text(&rt), format!("{code}title"));

    let (_project, mut rt, _language) = window(code, answers.clone());
    press_keys(&mut rt, "ctrl-shift-space");
    answered(&mut rt);
    assert_eq!(labels(&rt).len(), 7, "every name: {:?}", labels(&rt));
    press_keys(&mut rt, "ctrl-shift-space");
    answered(&mut rt);
    assert_eq!(labels(&rt), ["local", "read", "title"]);
    press_keys(&mut rt, "ctrl-shift-space");
    answered(&mut rt);
    assert_eq!(labels(&rt).len(), 7, "and back");

    for (code, note) in [("const a: bigint = ", "bigint"), ("a + ", "Nothing says")] {
        let (_project, mut rt, _language) = window(code, answers.clone());
        run(&rt, TYPE_MATCHING, Vec::new());
        wait_until(&mut rt, "the note", |s| {
            s.editor
                .language
                .tools
                .note()
                .is_some_and(|it| it.contains(note))
        });
        assert_eq!(labels(&rt), [""; 0]);
    }
}
