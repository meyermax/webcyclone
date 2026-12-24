//! The tests of what a click with Cmd goes to (N26, NV-06, NV-07, docs/decisions/0186).

use std::sync::Arc;

use rune::{PhysicalInput, Runtime};
use webcyclone_core::api::languages::{Location, Target};

use super::{
    super::{
        GO_TO_DECLARATION,
        link::{self, HINT, Leads},
        view::HOVER,
    },
    tools::{cmd, finds, place, point_after, press_on},
    *,
};
use crate::testing::{press_keys, tree_text};

const PAGE: &str = "https://example.com/a?b=c";
const TEXT: &str =
    "// See https://example.com/a?b=c.\nread('./data.json');\nread('gone/name.json');\nname;\n";

fn started() -> (TestProject, Runtime<State>, Arc<SampleLanguage>) {
    let project = TestProject::new()
        .file("src/data.json", "{\n  \"a\": 1\n}\n")
        .file("src/b.ts", "\n\nexport const name = 1;\n");
    let hover = HoverText {
        contents: "```typescript\nconst name: 1\n```\n\nSays more.".into(),
        range: None,
    };
    let answers = Answers {
        hover: Some(hover),
        ..Answers::default()
    };
    let (project, rt, language) = window_of(project, TEXT, answers);
    language.forget_the_questions();
    (project, rt, language)
}

fn declared(language: &SampleLanguage) -> Location {
    let there = place("src/b.ts", (2, 13), (2, 17));
    finds(language, Target::Declaration, vec![there.clone()]);
    there
}

fn caret_after(rt: &mut Runtime<State>, marker: &str) {
    let at = text(rt).find(marker).expect("the marker") + marker.len();
    put_caret(rt, at);
}

fn hold(rt: &mut Runtime<State>, mods: Mods) {
    rt.physical_input(PhysicalInput::Modifiers(mods));
    rt.frame(1. / 60.);
}

fn pointer_after(rt: &mut Runtime<State>, marker: &str) {
    let (x, y) = point_after(rt, marker);
    rt.pointer_move(x, y);
    answered(rt);
}

fn is_front(rt: &mut Runtime<State>, path: &str) {
    wait_until(rt, &format!("{path} is in front"), |s| {
        s.editor.front().is_some_and(|tab| tab.name == path)
    });
}

/// N26, NV-06: Cmd+click and the keys of Go to Declaration open the address of a page with the browser, the language is not
/// asked; Cmd+Alt+click and a click without the key do not.
#[test]
fn n26_nv06_a_person_opens_a_page() {
    let (_project, mut rt, language) = started();
    press_on(&mut rt, "https://exam", cmd());
    assert_eq!(rt.take_url_requests(), [PAGE]);
    press_on(&mut rt, "https://exam", Mods::default());
    press_on(&mut rt, "https://exam", Mods { alt: true, ..cmd() });
    answered(&mut rt);
    assert!(rt.take_url_requests().is_empty());
    language.forget_the_questions();
    caret_after(&mut rt, "https://exam");
    press_keys(&mut rt, "cmd-b");
    settle(&mut rt, 2);
    assert_eq!(rt.take_url_requests(), [PAGE]);
    assert_eq!(language.asked(), [""; 0]);
}

/// N26, SEC-1, docs/decisions/0186: an address in a text is no way out of the program for an agent or a plugin: the command
/// they run opens no page.
#[test]
fn n26_sec1_only_a_person_opens_a_page() {
    let (_project, mut rt, _language) = started();
    caret_after(&mut rt, "https://exam");
    let mut is_opened = true;
    webcyclone_core::for_agent(|| {
        rt.update(|s, tx| is_opened = link::run(s, GO_TO_DECLARATION, tx));
    });
    assert!(!is_opened);
    // As a plugin runs it: through the registry.
    let calls = rt.state.editor.link.as_ref().unwrap().calls.clone();
    let mut call = Some(calls.run_command(GO_TO_DECLARATION, Vec::new()).unwrap());
    let ended = std::thread::spawn(move || futures_lite::future::block_on(call.take().unwrap()));
    wait_until(&mut rt, "the command ended", |_| ended.is_finished());
    ended.join().unwrap().unwrap();
    answered(&mut rt);
    assert!(rt.take_url_requests().is_empty());
    rt.update(|s, tx| is_opened = link::run(s, GO_TO_DECLARATION, tx));
    assert!(is_opened);
    assert_eq!(rt.take_url_requests(), [PAGE]);
}

/// N26, NV-06: a path in a string opens its file, and Back returns; for a string that is no file the language is asked.
#[test]
fn n26_nv06_a_path_in_a_string_opens_its_file() {
    let (_project, mut rt, language) = started();
    declared(&language);
    press_on(&mut rt, "./da", cmd());
    is_front(&mut rt, "src/data.json");
    open_file(&mut rt, FILE);
    caret_after(&mut rt, "./da");
    press_keys(&mut rt, "cmd-b");
    is_front(&mut rt, "src/data.json");
    open_file(&mut rt, FILE);
    language.forget_the_questions();
    caret_after(&mut rt, "gone/na");
    press_keys(&mut rt, "cmd-b");
    is_front(&mut rt, "src/b.ts");
    assert_eq!(
        language.asked(),
        [format!("locate {FILE} 2:13 Declaration")]
    );
}

/// N26, NV-07: while Cmd is held, the name under the pointer has its declaration over it, with the file and the line; the
/// documentation of a pointer that rests does not come then. An address and a path say where they lead.
#[test]
fn n26_nv07_the_declaration_is_seen_while_cmd_is_held() {
    let (_project, mut rt, language) = started();
    declared(&language);
    let label = |rt: &Runtime<State>| {
        let elements = rt.elements();
        let hint = elements.iter().find(|it| it.key.as_deref() == Some(HINT));
        hint.and_then(|hint| hint.label.clone())
    };
    pointer_after(&mut rt, "\nna");
    assert_eq!(label(&rt), None);
    hold(&mut rt, cmd());
    // First the place, then what the language says of the name.
    answered(&mut rt);
    assert_eq!(label(&rt).as_deref(), Some("src/b.ts:3"));
    let shown = tree_text(&rt);
    assert!(shown.contains("const name: 1"), "{shown}");
    assert!(!shown.contains("Says more."), "{shown}");
    settle(&mut rt, 60);
    assert!(rt.presented(HOVER).is_none(), "the documentation");
    pointer_after(&mut rt, "https://exam");
    assert_eq!(label(&rt).as_deref(), Some("Open in Browser"));
    pointer_after(&mut rt, "./da");
    assert_eq!(label(&rt).as_deref(), Some("src/data.json"));
    let leads = |rt: &Runtime<State>| {
        let (range, leads) = rt.state.editor.language.link.leads()?;
        Some((text(rt)[range].to_owned(), leads.clone()))
    };
    let file = Leads::File("src/data.json".into());
    assert_eq!(leads(&rt), Some(("./data.json".into(), file)));
    // A string that is no file: the name in it is asked about by itself.
    language.forget_the_questions();
    pointer_after(&mut rt, "gone/na");
    let (name, _) = leads(&rt).expect("the language knows the name");
    assert_eq!(name, "name");
    hold(&mut rt, Mods::default());
    assert_eq!(label(&rt), None);
}

/// N26, NV-07: the documentation that is shown goes when the key is pressed: the declaration comes to its place.
#[test]
fn n26_nv07_the_documentation_gives_place_to_the_declaration() {
    let (_project, mut rt, language) = started();
    declared(&language);
    pointer_after(&mut rt, "\nna");
    settle(&mut rt, 40);
    wait_until(&mut rt, "the documentation", |s| {
        s.editor.language.hover().is_some()
    });
    hold(&mut rt, cmd());
    answered(&mut rt);
    assert!(rt.presented(HOVER).is_none());
    assert!(rt.presented(HINT).is_some());
}
