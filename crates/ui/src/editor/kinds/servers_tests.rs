//! The list of who answers for TypeScript, in the window (PL-11, L2, docs/decisions/0215).

use rune::Runtime;
use webcyclone_core::{
    SettingsLayer, TrustLevel,
    api::{language_servers::LanguageServer, values::Value},
    client_of_server,
    testing::{language_server, plugin},
};

use super::servers::{CHOOSE, PROGRAM, SETTING};
use crate::{
    editor::{
        menu::view::item_key,
        tests::{done, open, window},
    },
    testing::{TestProject, click, element_text, settle, wait_until},
    window::State,
};

/// A plugin with two servers for TypeScript and one for a language of its own.
fn comes(rt: &Runtime<State>) {
    let registry = &rt.state.project.as_ref().unwrap().registry;
    let of_css = LanguageServer {
        languages: vec!["css".into()],
        ..language_server("acme.tools.css")
    };
    let servers = ["acme.tools.fast", "acme.tools.strict"].map(language_server);
    let servers = servers.into_iter().chain([of_css]).map(Into::into);
    let plugin = plugin("acme.tools", servers.collect());
    registry.register(plugin, TrustLevel::ThirdParty).unwrap();
}

fn is_open(rt: &Runtime<State>) -> bool {
    rt.state.editor.parts.menu.open.is_some()
}

/// The rows of the list with the words of each; it opens for that.
fn rows(rt: &mut Runtime<State>) -> Vec<Option<String>> {
    done(rt, CHOOSE);
    settle(rt, 2);
    let rows = [
        "both",
        PROGRAM,
        "only:acme.tools.fast",
        "only:acme.tools.strict",
    ];
    rows.map(|row| element_text(rt, &item_key(row))).into()
}

/// The row that says it is the one that counts.
fn current(rt: &mut Runtime<State>) -> Vec<usize> {
    let rows = rows(rt).into_iter().enumerate();
    let current = rows.filter(|(_, words)| words.as_ref().unwrap().contains("current"));
    current.map(|(row, _)| row).collect()
}

fn chosen(s: &State) -> Option<Value> {
    let settings = &s.project.as_ref().unwrap().settings;
    settings.value_in(SettingsLayer::User, SETTING)
}

fn chooses(rt: &mut Runtime<State>, row: &str, to: &str) {
    click(rt, &item_key(row));
    settle(rt, 2);
    assert!(!is_open(rt), "it closes");
    let to = Some(Value::Text(to.to_owned()));
    wait_until(rt, "the choice is kept", |s| chosen(s) == to);
}

/// Without a server of a plugin there is nothing to choose, and the command says so.
#[test]
fn pl11_l2_without_a_plugin_there_is_no_choice() {
    let project = TestProject::new().file("a.ts", "a;\n");
    let mut rt = window(&project);
    open(&mut rt, "a.ts");
    done(&mut rt, CHOOSE);
    settle(&mut rt, 2);
    assert!(!is_open(&rt));
    let note = rt.state.editor.language.tools.note();
    assert!(note.is_some_and(|note| note.contains("No plugin")));
}

/// The list has the servers for TypeScript alone, says which answer now, and keeps what the person chooses.
#[test]
fn pl11_l2_the_person_chooses_who_answers_for_typescript() {
    let project = TestProject::new().file("a.ts", "a;\n");
    let mut rt = window(&project);
    open(&mut rt, "a.ts");
    comes(&rt);
    settle(&mut rt, 2);
    let words = rows(&mut rt);
    assert!(words.iter().all(Option::is_some), "{words:?}");
    // Whose they are, or a plugin could pass for the program.
    assert!(
        words[2].as_ref().unwrap().contains("(acme.tools)"),
        "{words:?}"
    );
    let of_css = element_text(&rt, &item_key("only:acme.tools.css"));
    assert_eq!(of_css, None);
    for server in ["acme.tools.fast", "acme.tools.strict"] {
        let restart = format!("{}.restart", client_of_server(server));
        assert!(element_text(&rt, &item_key(&restart)).is_some(), "{server}");
    }
    click(&mut rt, &item_key("both"));
    settle(&mut rt, 2);

    assert_eq!(current(&mut rt), [0]);
    chooses(&mut rt, "only:acme.tools.strict", "acme.tools.strict");
    let note = rt.state.editor.language.tools.note();
    assert!(note.is_some_and(|note| note.contains("Go to Symbol")));
    assert_eq!(current(&mut rt), [3]);
    chooses(&mut rt, PROGRAM, PROGRAM);
    assert_eq!(current(&mut rt), [1]);
    chooses(&mut rt, "both", "");
    assert_eq!(current(&mut rt), [0]);
}

/// The choice of a server that is not here says nothing here, and a project does not choose for the person.
#[test]
fn pl11_sec2_a_choice_holds_where_its_server_is() {
    let project = TestProject::new()
        .settings("[editor]\ntypescript-answers = \"acme.other.server\"\n")
        .file("a.ts", "a;\n");
    let mut rt = window(&project);
    open(&mut rt, "a.ts");
    comes(&rt);
    assert_eq!(current(&mut rt), [0]);
    let settings = rt.state.project.as_ref().unwrap().settings.clone();
    if let Ok(call) = settings.set(SettingsLayer::Project, SETTING, Value::Text(PROGRAM.into())) {
        call.detach();
    }
    settle(&mut rt, 10);
    assert_eq!(current(&mut rt), [0]);
}
