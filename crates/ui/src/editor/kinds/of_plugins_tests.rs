//! Who has the files that a plugin wants and the program has a language for, in the window (PL-11, SEC-1,
//! docs/decisions/0215).

use rune::Runtime;
use webcyclone_core::{
    SettingsLayer, TrustLevel,
    api::{languages::Language, settings::Settings as _, values::Value},
    testing::{language, plugin},
};
use webcyclone_view_api::{CHECKED, UNCHECKED};

use super::{
    of_plugins::{BAR, GIVE_ID, KEEP_ID, SETTING, line_key},
    types::FILE_TYPES,
};
use crate::{
    editor::tests::{open, window},
    settings_window::{self, Page, setting_key},
    testing::{TestProject, click, element, element_text, settle, wait_until},
    window::State,
};

/// A plugin with a language `toml` as the program has one, and one of its own for `*.lock` of the program and `*.own`.
fn comes(rt: &Runtime<State>) {
    let registry = &rt.state.project.as_ref().unwrap().registry;
    let toml = Language {
        comment: Some(";".into()),
        ..language("toml")
    };
    let locks = Language {
        extensions: vec!["env".into(), "own".into()],
        ..language("locks")
    };
    let plugin = plugin("acme.toml", vec![toml.into(), locks.into()]);
    registry.register(plugin, TrustLevel::ThirdParty).unwrap();
}

fn front(s: &State) -> &str {
    &s.editor.front().expect("a text").language
}

/// What starts a comment in the language that counts for `id`.
fn comment(s: &State, id: &str) -> Option<String> {
    let registry = &s.project.as_ref().unwrap().registry;
    registry.find::<Language>(id)?.value.comment.clone()
}

fn answers(s: &State) -> String {
    let settings = &s.project.as_ref().unwrap().settings;
    match settings.get(SETTING.into()) {
        Ok(Value::Text(answers)) => answers,
        other => panic!("{other:?}"),
    }
}

/// SEC-1: a plugin has none of the files of the program by being there: the bar over such a file says which plugin wants
/// it, and the file changes its language when the person gives it; the answer holds for the next file and is not asked for
/// again.
#[test]
fn pl11_sec1_a_plugin_has_the_files_the_person_gives_it() {
    let project = TestProject::new()
        .file("a.env", "A=1\n")
        .file("b.env", "B=1\n")
        .file("c.own", "c\n")
        .file("d.ts", "d;\n");
    let mut rt = window(&project);
    open(&mut rt, "a.env");
    assert_eq!(front(&rt.state), "dotenv");
    comes(&rt);
    settle(&mut rt, 3);
    assert_eq!(front(&rt.state), "dotenv", "nobody was asked");
    let says = element_text(&rt, BAR).expect("the question");
    for part in ["acme.toml", "*.env", "Title"] {
        assert!(says.contains(part), "{part}: {says}");
    }
    // What nobody else has is the plugin's without a question.
    open(&mut rt, "c.own");
    assert_eq!(front(&rt.state), "locks");
    assert!(element_text(&rt, BAR).is_none());
    open(&mut rt, "d.ts");
    assert!(element_text(&rt, BAR).is_none());

    open(&mut rt, "a.env");
    click(&mut rt, GIVE_ID);
    wait_until(&mut rt, "the plugin has it", |s| front(s) == "locks");
    assert!(element_text(&rt, BAR).is_none());
    assert_eq!(answers(&rt.state), "acme.toml/locks = plugin");
    open(&mut rt, "b.env");
    assert_eq!(front(&rt.state), "locks");
    assert!(element_text(&rt, BAR).is_none());
}

/// SEC-1: the same name of a language is the one of the program until the person says otherwise; who keeps it is not asked
/// again, and the page of the settings has the answer and changes it.
#[test]
fn pl11_sec1_the_page_has_the_answers_and_changes_them() {
    let project = TestProject::new().file("a.toml", "a = 1\n");
    let mut rt = window(&project);
    open(&mut rt, "a.toml");
    comes(&rt);
    settle(&mut rt, 3);
    assert_eq!(comment(&rt.state, "toml").as_deref(), Some("#"));
    click(&mut rt, KEEP_ID);
    wait_until(&mut rt, "the answer", |s| {
        answers(s) == "acme.toml/toml = program"
    });
    settle(&mut rt, 2);
    assert!(element_text(&rt, BAR).is_none());
    assert_eq!(comment(&rt.state, "toml").as_deref(), Some("#"));

    rt.update(|s, tx| settings_window::open_at(s, Page::FILE_TYPES, tx));
    settle(&mut rt, 5);
    // The answers are switches, not a row of a setting.
    assert!(rt.find(&setting_key(FILE_TYPES)).is_some());
    assert!(rt.find(&setting_key(SETTING)).is_none());
    let line = line_key("acme.toml", "toml");
    let says = |rt: &Runtime<State>| element(rt, &line).test_id;
    assert_eq!(says(&rt).as_deref(), Some(UNCHECKED));
    click(&mut rt, &line);
    wait_until(&mut rt, "the plugin has the name", |s| {
        comment(s, "toml").as_deref() == Some(";")
    });
    settle(&mut rt, 2);
    assert_eq!(says(&rt).as_deref(), Some(CHECKED));
    click(&mut rt, &line);
    wait_until(&mut rt, "it is taken back", |s| {
        comment(s, "toml").as_deref() == Some("#")
    });
    // The other language of the plugin has no answer yet.
    assert_eq!(answers(&rt.state), "acme.toml/toml = program");
}

/// SEC-2: the settings of a project give nothing to a plugin, also of a project that is trusted.
#[test]
fn pl11_sec2_a_project_does_not_answer_for_the_person() {
    let project = TestProject::new().file("a.toml", "a = 1\n");
    let mut rt = window(&project);
    open(&mut rt, "a.toml");
    comes(&rt);
    let settings = rt.state.project.as_ref().unwrap().settings.clone();
    let value = Value::Text("acme.toml/toml = plugin".into());
    if let Ok(call) = settings.set(SettingsLayer::Project, SETTING, value) {
        call.detach();
    }
    settle(&mut rt, 10);
    assert_eq!(comment(&rt.state, "toml").as_deref(), Some("#"));
    assert!(element_text(&rt, BAR).is_some());
}

/// L14: a pattern of the person is an answer already: such a file is not asked about.
#[test]
fn pl11_l14_a_file_with_a_type_of_the_person_is_not_asked_about() {
    let project = TestProject::new()
        .settings("[editor]\nfile-types = \"*.toml = json\"\n")
        .file("a.toml", "a = 1\n");
    let mut rt = window(&project);
    open(&mut rt, "a.toml");
    comes(&rt);
    wait_until(&mut rt, "the type of the person", |s| front(s) == "json");
    settle(&mut rt, 3);
    assert!(element_text(&rt, BAR).is_none());
}
