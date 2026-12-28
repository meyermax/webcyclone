//! The window New Project and the templates of the person (U53, UI-04, UI-05, docs/decisions/0191).

use webcyclone_core::{
    api::{commands::Argument, values::Value},
    project_templates::{self as templates, FOLDER, TEMPLATES},
    writes,
};

use super::*;
use crate::{
    projects::{
        new::{
            CANCEL_ID, CARD_ID, CREATE_ID, DIRECTORY_ID, FORGET_ID, GIT_ID, NAME_ID, STATUS_ID,
            own_key, template_key,
        },
        welcome::WELCOME_NEW_ID,
    },
    testing::{press_keys, type_text},
};

/// The projects of the person are in a directory of the test.
fn person(projects: &Path) -> Person {
    let projects = projects.display().to_string();
    Person::new().settings(&format!("[app]\nprojects-directory = {projects:?}\n"))
}

fn press(desk: &mut Desk, key: &str) {
    let key = key.to_owned();
    let front = &mut desk.front().rt;
    front.update({
        let key = key.clone();
        move |_, tx| tx.scroll_into_view(key)
    });
    desk.settle(3);
    click(&mut desk.front().rt, &key);
    desk.settle(3);
}

fn is_there(desk: &mut Desk, key: &str) -> bool {
    desk.front().rt.find(key).is_some()
}

/// The window with a name in it. No repository: there is no git here.
fn named(desk: &mut Desk, name: &str) {
    desk.run(NEW_PROJECT);
    desk.wait("the window", |desk| is_there(desk, CARD_ID));
    desk.settle(30);
    type_text(&mut desk.front().rt, name);
    press(desk, GIT_ID);
}

fn text_in(desk: &mut Desk, key: &str) -> String {
    element_text(&desk.front().rt, key).unwrap_or_default()
}

fn directory_is(desk: &mut Desk, path: &Path) -> bool {
    text_in(desk, DIRECTORY_ID).contains(&format!("{:?}", path.display().to_string()))
}

/// UI-04: the directory follows the name in the directory of the projects; the files are of the chosen template with the
/// name; the project opens, trusted. A directory with files is told of and stays.
#[test]
fn u53_ui04_a_new_project_has_the_files_of_its_template() {
    let home = tempfile::tempdir().unwrap();
    let projects = home.path().canonicalize().unwrap();
    let person = person(&projects);
    let mut desk = Desk::start(&person, None);
    assert!(is_there(&mut desk, WELCOME_NEW_ID));
    press(&mut desk, WELCOME_NEW_ID);
    desk.wait("the window", |desk| is_there(desk, CARD_ID));
    press(&mut desk, CREATE_ID);
    let refused = text_in(&mut desk, STATUS_ID);
    let no_name = rust_i18n::t!("new_project.no_name");
    assert!(refused.contains(&*no_name), "{refused}");
    press(&mut desk, CANCEL_ID);
    assert!(!is_there(&mut desk, CARD_ID));

    named(&mut desk, "My Shop");
    let root = projects.join("My Shop");
    assert!(
        directory_is(&mut desk, &root),
        "{}",
        text_in(&mut desk, DIRECTORY_ID)
    );
    press(&mut desk, &template_key("node"));
    press(&mut desk, CREATE_ID);
    desk.wait("the project", |desk| desk.titles() == ["My Shop"]);
    desk.wait("the trust", |desk| {
        let project = desk.project(&root).rt.state.project.clone();
        project.is_some_and(|project| project.trust.is_trusted())
    });
    let main = std::fs::read_to_string(root.join("src/index.js")).unwrap();
    assert!(main.contains("Hello from My Shop"));

    named(&mut desk, "My Shop");
    press(&mut desk, CREATE_ID);
    desk.wait("the refusal", |desk| {
        text_in(desk, STATUS_ID).contains("There are files")
    });
    // Another directory, which the name does not move any more.
    press(&mut desk, DIRECTORY_ID);
    press_keys(&mut desk.front().rt, "cmd-a");
    let other = projects.join("other");
    type_text(&mut desk.front().rt, &other.display().to_string());
    press(&mut desk, NAME_ID);
    type_text(&mut desk.front().rt, "!");
    desk.settle(3);
    assert!(
        directory_is(&mut desk, &other),
        "{}",
        text_in(&mut desk, DIRECTORY_ID)
    );
    press(&mut desk, CREATE_ID);
    desk.wait("both", |desk| desk.titles().len() == 2);
    assert_eq!(std::fs::read_dir(&other).unwrap().count(), 0, "it is empty");
}

/// UI-04: a template that a program makes runs its line in the window of the project, once.
#[test]
fn u53_ui04_the_line_of_a_template_runs_in_the_project() {
    let home = tempfile::tempdir().unwrap();
    let projects = home.path().canonicalize().unwrap();
    let person = person(&projects);
    let mut desk = Desk::start(&person, None);
    named(&mut desk, "app");
    press(&mut desk, &template_key("vite"));
    let vite = TEMPLATES.iter().find(|template| template.id == "vite");
    let line = vite.unwrap().line.unwrap();
    assert!(text_in(&mut desk, CARD_ID).contains(line));
    press(&mut desk, CREATE_ID);
    let root = projects.join("app");
    let ran = |desk: &mut Desk| {
        let project = desk.project(&root).rt.state.project.clone();
        project.map(|project| project.runs.runs.lock().list.recent.clone())
    };
    desk.wait("the project", |desk| desk.titles() == ["app"]);
    desk.wait("the line", |desk| {
        ran(desk).is_some_and(|ran| !ran.is_empty())
    });
    desk.settle(20);
    assert_eq!(ran(&mut desk), Some(vec![line.to_owned()]));
}

/// UI-05: the project of the window becomes a template with a name, a taken name is asked for again; the template is in the
/// window New Project and makes a project; Delete Template puts it into the trash.
#[test]
fn u53_ui05_a_project_is_saved_as_a_template() {
    let home = tempfile::tempdir().unwrap();
    let projects = home.path().canonicalize().unwrap();
    let person = person(&projects);
    let project = Directory::new("shop").file("src/a.ts", "let a;\n");
    let project = project.file("package.json", "{ \"name\": \"shop\" }\n");
    let folder = person.paths().settings().with_file_name(FOLDER);
    let mut desk = Desk::start(&person, Some(project.root()));
    let save = |desk: &mut Desk, name: &str| {
        let name = Value::Text(name.to_owned());
        desk.run_with(SAVE_TEMPLATE_AS, vec![Argument::new(TEXT, name)]);
    };
    desk.run(SAVE_TEMPLATE);
    desk.wait("the question", |desk| {
        desk.front().rt.state.palettes.open.is_some()
    });
    press_keys(&mut desk.front().rt, "cmd-a");
    type_text(&mut desk.front().rt, "Ours");
    press_keys(&mut desk.front().rt, "enter");
    desk.wait("the template", |_| !templates::own(&folder).is_empty());
    desk.wait("the word about it", |desk| {
        let rt = &desk.front().rt;
        crate::testing::tree_text(rt).contains("the template “Ours” now")
    });
    assert!(desk.front().rt.state.palettes.open.is_none());
    save(&mut desk, "Ours");
    desk.wait("the question again", |desk| {
        desk.front().rt.state.palettes.open.is_some()
    });
    press_keys(&mut desk.front().rt, "escape");
    desk.settle(5);

    named(&mut desk, "second");
    desk.wait("the template in the list", |desk| {
        is_there(desk, &own_key("Ours"))
    });
    press(&mut desk, &own_key("Ours"));
    assert!(text_in(&mut desk, CARD_ID).contains("shop"));
    press(&mut desk, CREATE_ID);
    desk.wait("both", |desk| desk.titles() == ["shop", "second"]);
    let manifest = std::fs::read_to_string(projects.join("second/package.json")).unwrap();
    assert!(manifest.contains("\"second\""), "{manifest}");
    assert!(projects.join("second/src/a.ts").is_file());

    let trash = tempfile::tempdir().unwrap();
    let trashed = writes::trash_into(trash.path());
    named(&mut desk, "third");
    desk.wait("the template in the list", |desk| {
        is_there(desk, &own_key("Ours"))
    });
    press(&mut desk, &own_key("Ours"));
    press(&mut desk, FORGET_ID);
    desk.wait("the trash", |_| trashed.trashed() == [folder.join("Ours")]);
    desk.settle(10);
    assert!(!is_there(&mut desk, &own_key("Ours")));
    assert!(!is_there(&mut desk, FORGET_ID));
}
