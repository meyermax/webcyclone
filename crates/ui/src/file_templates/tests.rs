//! The templates of files in the window (U32, UI-57, docs/decisions/0193).

use std::{fs, path::PathBuf};

use rune::Runtime;
use webcyclone_core::writes;

use super::*;
use crate::{
    editor::{files::question, kinds::protection::is_protected},
    palettes,
    testing::{
        TestProject, click, headless, open_file, press_keys, settle, type_text, until_open,
        wait_until,
    },
    window::State,
};

fn window(project: &TestProject) -> Runtime<State> {
    let mut rt = headless(State::opening(project.startup(), None), false);
    until_open(&mut rt);
    settle(&mut rt, 2);
    rt
}

/// A template of the person.
fn own(project: &TestProject, path: &str) -> PathBuf {
    store::of_the_person(&project.paths()).join(path)
}

fn write(file: &Path, text: &str) {
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    fs::write(file, text).unwrap();
}

/// The three files of a module of Nest.
fn nest(project: &TestProject) {
    for part in ["controller", "module", "service"] {
        let file = own(
            project,
            &format!("Nest Module/${{NAME}}/${{NAME}}.{part}.ts"),
        );
        write(&file, &format!("// {part} of ${{NAME_PASCAL}}\n"));
    }
}

fn run(rt: &mut Runtime<State>, command: &str, args: &[(&str, &str)]) {
    let args = args.iter();
    let args = args.map(|(name, value)| Argument::new(*name, *value));
    let runner = &rt.state.project.as_ref().expect("a project").runner;
    runner
        .execute_by_person(command.into(), args.collect())
        .unwrap_or_else(|error| panic!("{command}: {error}"));
    settle(rt, 2);
}

/// What the plugin asks the person: `show-list…` or `ask-text…`.
#[track_caller]
fn until_asked(rt: &mut Runtime<State>, what: &str) {
    wait_until(rt, what, |s| {
        let open = s.palettes.open.as_ref();
        let request = open.and_then(|open| open.request.as_ref());
        request.is_some_and(|request| request.described().starts_with(what))
    });
    settle(rt, 2);
}

fn rows(rt: &mut Runtime<State>) -> Vec<String> {
    wait_until(rt, "the rows", |s| !palettes::labels(s).is_empty());
    palettes::labels(&rt.state)
}

/// Takes the row with this label.
#[track_caller]
fn take(rt: &mut Runtime<State>, label: &str) {
    let rows = rows(rt);
    let index = rows.iter().position(|row| row == label);
    let index = index.unwrap_or_else(|| panic!("no {label} among {rows:?}"));
    rt.update(move |s, tx| palettes::choose(s, index, tx));
    settle(rt, 2);
}

/// Another text in the field, and Enter.
fn answer(rt: &mut Runtime<State>, text: &str) {
    press_keys(rt, "cmd-a");
    type_text(rt, text);
    press_keys(rt, "enter");
    settle(rt, 2);
}

#[track_caller]
fn until_in_front(rt: &mut Runtime<State>, end: &str) {
    wait_until(rt, end, |s| {
        s.editor.front().is_some_and(|tab| tab.name.ends_with(end))
    });
    settle(rt, 2);
}

fn read(project: &TestProject, path: &str) -> Option<String> {
    fs::read_to_string(project.root().join(path)).ok()
}

/// LG-042: in a project of NestJS there are templates of its parts, and the nearest module has the new class; a project
/// without it has none.
#[test]
fn l19_lg042_a_service_of_nest() {
    let module = "import { Module } from '@nestjs/common';\n\n@Module({\n  providers: [],\n})\nexport class AppModule {}\n";
    let project = TestProject::new()
        .file(
            "package.json",
            r#"{ "dependencies": { "@nestjs/common": "11" } }"#,
        )
        .file("src/app.module.ts", module);
    let mut rt = window(&project);
    run(&mut rt, NEW, &[(ELEMENT, "src")]);
    until_asked(&mut rt, "show-list file-templates.templates");
    let own = [
        "NestJS Module",
        "NestJS Controller",
        "NestJS Service",
        "NestJS Resource",
    ];
    let shown = rows(&mut rt);
    assert!(
        own.iter().all(|name| shown.iter().any(|row| row == name)),
        "{shown:?}"
    );
    take(&mut rt, "NestJS Service");
    until_asked(&mut rt, "ask-text file-templates.name");
    answer(&mut rt, "price list");
    until_in_front(&mut rt, "src/price-list/price-list.service.ts");
    let text = read(&project, "src/price-list/price-list.service.ts").unwrap();
    assert!(text.contains("export class PriceListService {}"), "{text}");
    wait_until(&mut rt, "the module", |_| {
        let module = read(&project, "src/app.module.ts").unwrap();
        module.contains("providers: [PriceListService]")
            && module.contains("from './price-list/price-list.service';")
    });
}

/// UI-57: one template makes several files at once, in the directory of the row, with the directories its paths name; the
/// first one opens. When one of them is there nothing is made, and the name is asked for again.
#[test]
fn u32_ui57_a_template_makes_several_files() {
    let project = TestProject::new()
        .file("src/a.ts", "a\n")
        .file("src/users/users.service.ts", "mine\n");
    nest(&project);
    let mut rt = window(&project);
    run(&mut rt, NEW, &[(ELEMENT, "src/a.ts")]);
    until_asked(&mut rt, "show-list file-templates.templates");
    assert_eq!(rows(&mut rt), ["New Template…", "Nest Module"]);
    take(&mut rt, "Nest Module");
    until_asked(&mut rt, "ask-text file-templates.name");
    answer(&mut rt, "users");
    until_asked(
        &mut rt,
        "ask-text file-templates.name \"users\" error file_templates.is_taken",
    );
    let made = |name: &str, part: &str| read(&project, &format!("src/{name}/{name}.{part}.ts"));
    assert_eq!(made("users", "controller"), None, "every one or none");
    assert_eq!(made("users", "module"), None);
    assert_eq!(made("users", "service").as_deref(), Some("mine\n"));

    answer(&mut rt, "user-roles");
    until_in_front(&mut rt, "src/user-roles/user-roles.controller.ts");
    for part in ["controller", "module", "service"] {
        let text = made("user-roles", part);
        assert_eq!(text, Some(format!("// {part} of UserRoles\n")));
    }
}

/// UI-57: a file is a template of one file; the person may type its whole name and directories above it. Without a row the
/// file goes to the directory of the document in front. Names that lead out of there are asked for again.
#[test]
fn u32_ui57_a_template_of_one_file_has_the_name_of_its_file() {
    let project = TestProject::new().file("web/a.ts", "a\n");
    let text = "export const ${NAME} = `${name}`; // ${DIR_PATH}\n";
    write(&own(&project, "React Component.view.tsx"), text);
    let mut rt = window(&project);
    open_file(&mut rt, "web/a.ts");
    run(&mut rt, NEW, &[]);
    until_asked(&mut rt, "show-list file-templates.templates");
    take(&mut rt, "React Component");
    until_asked(&mut rt, "ask-text file-templates.name");
    for wrong in ["", "../Up", "a//b", "a/./b", "a\\b"] {
        answer(&mut rt, wrong);
        let again = format!("ask-text file-templates.name {wrong:?} error file_templates.no_name");
        until_asked(&mut rt, &again);
    }
    answer(&mut rt, "parts/Menu.view.tsx");
    until_in_front(&mut rt, "web/parts/Menu.view.tsx");
    let made = read(&project, "web/parts/Menu.view.tsx");
    let expected = "export const Menu = `${name}`; // web/parts\n";
    assert_eq!(made.as_deref(), Some(expected));
}

/// UI-57: a variable the program does not know is asked for, one after another, each once; the includes are asked about
/// too. Nothing is made before the last answer.
#[test]
fn u32_ui57_the_other_variables_are_asked_for() {
    let project = TestProject::new();
    write(&own(&project, "includes/Header.md"), "Ticket ${TICKET}\n");
    let text = "#parse(\"Header.md\")\n${NAME} by ${AUTHOR}, ${TICKET}\n";
    write(&own(&project, "Note.md"), text);
    let mut rt = window(&project);
    let of = [(TEMPLATE, "Note"), (DIRECTORY, "")];
    run(&mut rt, ASK_NAME, &of);
    until_asked(&mut rt, "ask-text file-templates.name");
    answer(&mut rt, "one");
    let asks = "ask-text file-templates.value \"\" error file_templates.value_of";
    until_asked(&mut rt, asks);
    assert_eq!(read(&project, "one.md"), None);
    answer(&mut rt, "WC=1");
    wait_until(&mut rt, "the next one", |s| {
        let open = s.palettes.open.as_ref();
        let request = open.and_then(|open| open.request.as_ref());
        request.is_some_and(|request| format!("{request:?}").contains("AUTHOR"))
    });
    answer(&mut rt, "");
    until_in_front(&mut rt, "one.md");
    let made = read(&project, "one.md");
    assert_eq!(made.as_deref(), Some("Ticket WC=1\none by , WC=1\n"));
}

/// UI-57: the project has templates too, for everybody who works on it: its own one goes before the one of the person with
/// the same name. The includes and the links are no templates.
#[test]
fn u32_ui57_the_project_has_templates_of_its_own() {
    let project = TestProject::new()
        .file(".webcyclone/file-templates/Note.md", "of the project\n")
        .file(".webcyclone/file-templates/includes/Header.md", "")
        .file("secret.txt", "secret\n");
    write(&own(&project, "Note.md"), "of the person\n");
    write(&own(&project, "note two.md"), "");
    #[cfg(unix)]
    std::os::unix::fs::symlink(
        project.root().join("secret.txt"),
        project.root().join(".webcyclone/file-templates/Link.txt"),
    )
    .unwrap();
    let store = Store::new(Some(&project.paths()), project.root());
    assert_eq!(store.include("Header.md").as_deref(), Some(""));
    for not_an_include in ["../Note.md", "../../../secret.txt", "", "."] {
        assert_eq!(store.include(not_an_include), None, "{not_an_include}");
    }
    let templates = store.all();
    let names: Vec<_> = templates
        .iter()
        .map(|template| (template.name.as_str(), template.is_of_the_project))
        .collect();
    assert_eq!(names, [("Note", true), ("note two", false)]);
    let mut rt = window(&project);
    run(
        &mut rt,
        MAKE,
        &[(TEXT, "x"), (TEMPLATE, "Note"), (DIRECTORY, "")],
    );
    until_in_front(&mut rt, "x.md");
    assert_eq!(read(&project, "x.md").as_deref(), Some("of the project\n"));
}

/// UI-57, Save File as Template…: the text as the person sees it is a template that gives the same text; it opens, and it
/// can be edited without a question. Nothing is written over. New Template… makes an empty one, of several files too.
#[test]
fn u32_ui57_a_file_is_saved_as_a_template() {
    let project = TestProject::new()
        .settings("[editor]\nautosave = false\n")
        .file("src/a.ts", "`${NAME}`\n");
    let mut rt = window(&project);
    open_file(&mut rt, "src/a.ts");
    type_text(&mut rt, "x");
    run(&mut rt, SAVE_FILE, &[]);
    until_asked(&mut rt, "ask-text file-templates.template-name \"a.ts\"");
    answer(&mut rt, "Mine.ts");
    until_in_front(&mut rt, "/file-templates/Mine.ts");
    let saved = fs::read_to_string(own(&project, "Mine.ts")).unwrap();
    assert_eq!(saved, "x`${DS}{NAME}`\n");
    let name = rt.state.editor.front().unwrap().name.clone();
    assert!(!is_protected(&rt.state.editor, &name), "it is the person's");

    run(&mut rt, NEW_TEMPLATE, &[]);
    until_asked(&mut rt, "ask-text file-templates.template-name");
    for (wrong, why) in [
        ("Mine.ts", "is_taken"),
        ("../x.ts", "no_name"),
        (".x", "no_name"),
    ] {
        answer(&mut rt, wrong);
        let again =
            format!("ask-text file-templates.template-name {wrong:?} error file_templates.{why}");
        until_asked(&mut rt, &again);
    }
    answer(&mut rt, "Pair/${NAME}.test.ts");
    until_in_front(&mut rt, "/file-templates/Pair/${NAME}.test.ts");
    let found = Store::new(Some(&project.paths()), project.root()).find("Pair");
    assert_eq!(found.unwrap().files[0].makes, "${NAME}.test.ts");
}

/// UI-57: the list of the templates opens a file of one; Delete asks which one of the person and moves it to the Trash.
#[test]
fn u32_ui57_a_template_is_edited_and_deleted() {
    let trash = tempfile::tempdir().unwrap();
    let trashed = writes::trash_into(trash.path());
    let project = TestProject::new().file(".webcyclone/file-templates/Theirs.md", "");
    write(&own(&project, "Mine.md"), "mine\n");
    let mut rt = window(&project);
    run(&mut rt, SHOW, &[]);
    until_asked(&mut rt, "show-list file-templates.files");
    assert_eq!(rows(&mut rt), ["New Template…", "Mine", "Theirs"]);
    take(&mut rt, "Mine");
    until_in_front(&mut rt, "/file-templates/Mine.md");

    run(&mut rt, DELETE, &[]);
    until_asked(&mut rt, "show-list file-templates.files");
    assert_eq!(
        rows(&mut rt),
        ["Mine"],
        "the one of the project is a file of it"
    );
    take(&mut rt, "Mine");
    wait_until(&mut rt, "the question", question::is_asked);
    settle(&mut rt, 30);
    click(&mut rt, question::DELETE_ID);
    wait_until(&mut rt, "it is gone", |_| {
        !own(&project, "Mine.md").exists()
    });
    assert_eq!(trashed.trashed().len(), 1);
}
